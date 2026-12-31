#include "KBVEPostViewExtension.h"
#include "KBVEPostRects.h"
#include "KBVEPostShaders.h"

#include "FXRenderingUtils.h"
#include "PixelShaderUtils.h"
#include "PostProcess/PostProcessMaterialInputs.h"
#include "RenderGraphBuilder.h"
#include "RenderGraphUtils.h"
#include "RHIStaticStates.h"
#include "SceneView.h"
#include "ScreenPass.h"

static TAutoConsoleVariable<int32> CVarKBVEPostEnable(
	TEXT("r.KBVEPost.Enable"), 0,
	TEXT("Enable the KBVE stylized post-process (watercolour + cel + ink). 0 = off, 1 = on."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<int32> CVarKBVEPostRadius(
	TEXT("r.KBVEPost.Radius"), 3,
	TEXT("Anisotropic Kuwahara sample radius, 0-16 (wash spread). 0 skips the wash."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostWatercolorStrength(
	TEXT("r.KBVEPost.WatercolorStrength"), 0.3f,
	TEXT("Pre-smoothing flatten toward the cel-ready result (0 = original, and skips the wash)."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostBands(
	TEXT("r.KBVEPost.Bands"), 4.0f,
	TEXT("Number of cel luminance bands (anime flat shading)."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostEdgeStrength(
	TEXT("r.KBVEPost.EdgeStrength"), 3.0f,
	TEXT("Ink outline darkening strength (Sobel gain)."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostEdgeThreshold(
	TEXT("r.KBVEPost.EdgeThreshold"), 0.4f,
	TEXT("Sobel luma-gradient threshold — higher = silhouettes only, fewer texture lines."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostSaturation(
	TEXT("r.KBVEPost.Saturation"), 1.25f,
	TEXT("Output saturation multiplier (anime color pop)."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostBrightness(
	TEXT("r.KBVEPost.Brightness"), 1.05f,
	TEXT("Output brightness lift (Ghibli bright look)."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostBandSoftness(
	TEXT("r.KBVEPost.BandSoftness"), 0.3f,
	TEXT("Softness of cel band transitions (0 = hard toon step)."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<float> CVarKBVEPostDetailRecover(
	TEXT("r.KBVEPost.DetailRecover"), 6.0f,
	TEXT("Sobel-driven un-banding — higher keeps more fine detail (grass) out of the cel bands."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<int32> CVarKBVEPostMask(
	TEXT("r.KBVEPost.Mask"), 1,
	TEXT("Restrict the toon pass to Custom-Depth-Stencil tagged meshes. 0 = whole screen, 1 = tagged objects only."),
	ECVF_RenderThreadSafe);

static TAutoConsoleVariable<int32> CVarKBVEPostDebug(
	TEXT("r.KBVEPost.Debug"), 0,
	TEXT("Tint stencil-tagged pixels red to verify masking. 0 = off, 1 = on."),
	ECVF_RenderThreadSafe);

FKBVEPostViewExtension::FKBVEPostViewExtension(const FAutoRegister& AutoRegister)
	: FSceneViewExtensionBase(AutoRegister)
{
}

namespace
{
	bool ShouldStyle(const FSceneView& View)
	{
		// The shaders are compiled for SM5 and up, so mobile and web views have none to run.
		return CVarKBVEPostEnable.GetValueOnRenderThread() != 0
			&& View.GetFeatureLevel() >= ERHIFeatureLevel::SM5
			&& !View.bIsSceneCapture && !View.bIsReflectionCapture && !View.bIsPlanarReflection
			&& View.Family->EngineShowFlags.PostProcessing;
	}

	FKBVEPostViewParameters ViewParameters(const FScreenPassTexture& Input, const FIntRect& OutputRect)
	{
		const FScreenPassTextureViewportParameters Viewport =
			GetScreenPassTextureViewportParameters(FScreenPassTextureViewport(Input));
		const FScreenTransform ToInput = FScreenTransform::ChangeRectFromTo(OutputRect, Input.ViewRect);

		FKBVEPostViewParameters Out;
		Out.SvPositionToUVScale = ToInput.Scale * Viewport.ExtentInverse;
		Out.SvPositionToUVBias = ToInput.Bias * Viewport.ExtentInverse;
		Out.UVMin = Viewport.UVViewportBilinearMin;
		Out.UVMax = Viewport.UVViewportBilinearMax;
		Out.TexelSize = Viewport.ExtentInverse;
		return Out;
	}

	FScreenPassTexture AddPaintPasses(FRDGBuilder& GraphBuilder, FGlobalShaderMap* ShaderMap, const FScreenPassTexture& SceneColor, int32 Radius, float Strength)
	{
		FRHISamplerState* BilinearClamp = TStaticSamplerState<SF_Bilinear, AM_Clamp, AM_Clamp, AM_Clamp>::GetRHI();
		const FKBVEPostViewParameters View = ViewParameters(SceneColor, SceneColor.ViewRect);

		// Signed flow in xy, so the scene colour's own format would not hold it.
		const FRDGTextureDesc TensorDesc = FRDGTextureDesc::Create2D(SceneColor.Texture->Desc.Extent, PF_FloatRGBA,
			FClearValueBinding::None, TexCreate_RenderTargetable | TexCreate_ShaderResource);
		const FScreenPassRenderTarget Tensor(GraphBuilder.CreateTexture(TensorDesc, TEXT("KBVEPost.Tensor")),
			SceneColor.ViewRect, ERenderTargetLoadAction::ENoAction);
		{
			FKBVEPostStructureTensorPS::FParameters* PassParameters = GraphBuilder.AllocParameters<FKBVEPostStructureTensorPS::FParameters>();
			PassParameters->View = View;
			PassParameters->ColorTexture = SceneColor.Texture;
			PassParameters->ColorSampler = BilinearClamp;
			PassParameters->RenderTargets[0] = Tensor.GetRenderTargetBinding();

			TShaderMapRef<FKBVEPostStructureTensorPS> PixelShader(ShaderMap);
			FPixelShaderUtils::AddFullscreenPass(GraphBuilder, ShaderMap, RDG_EVENT_NAME("KBVEPost.StructureTensor"), PixelShader, PassParameters, Tensor.ViewRect);
		}

		const FScreenPassRenderTarget Painted = FScreenPassRenderTarget::CreateFromInput(
			GraphBuilder, SceneColor, ERenderTargetLoadAction::ENoAction, TEXT("KBVEPost.Painted"));
		{
			FKBVEPostKuwaharaPS::FParameters* PassParameters = GraphBuilder.AllocParameters<FKBVEPostKuwaharaPS::FParameters>();
			PassParameters->View = View;
			PassParameters->ColorTexture = SceneColor.Texture;
			PassParameters->ColorSampler = BilinearClamp;
			PassParameters->TensorTexture = Tensor.Texture;
			PassParameters->TensorSampler = BilinearClamp;
			PassParameters->Radius = Radius;
			PassParameters->WatercolorStrength = Strength;
			PassParameters->RenderTargets[0] = Painted.GetRenderTargetBinding();

			TShaderMapRef<FKBVEPostKuwaharaPS> PixelShader(ShaderMap);
			FPixelShaderUtils::AddFullscreenPass(GraphBuilder, ShaderMap, RDG_EVENT_NAME("KBVEPost.Kuwahara"), PixelShader, PassParameters, Painted.ViewRect);
		}
		return Painted;
	}
}

void FKBVEPostViewExtension::SubscribeToPostProcessingPass(EPostProcessingPass Pass, const FSceneView& InView, FAfterPassCallbackDelegateArray& InOutPassCallbacks, bool bIsPassEnabled)
{
	if (Pass == EPostProcessingPass::Tonemap && bIsPassEnabled && ShouldStyle(InView))
	{
		InOutPassCallbacks.Add(FAfterPassCallbackDelegate::CreateRaw(this, &FKBVEPostViewExtension::AfterTonemap_RenderThread));
	}
}

FScreenPassTexture FKBVEPostViewExtension::AfterTonemap_RenderThread(FRDGBuilder& GraphBuilder, const FSceneView& View, const FPostProcessMaterialInputs& Inputs)
{
	FRDGTextureSRVRef CustomStencilSRV = nullptr;
	if (Inputs.SceneTextures.SceneTextures)
	{
		CustomStencilSRV = Inputs.SceneTextures.SceneTextures->GetParameters()->CustomStencilTexture;
	}
	if (CustomStencilSRV == nullptr)
	{
		return Inputs.ReturnUntouchedSceneColorForPostProcessing(GraphBuilder);
	}

	const FScreenPassTexture SceneColor = FScreenPassTexture::CopyFromSlice(GraphBuilder, Inputs.GetInput(EPostProcessMaterialInput::SceneColor));
	FGlobalShaderMap* ShaderMap = GetGlobalShaderMap(View.GetFeatureLevel());
	const bool bMask = CVarKBVEPostMask.GetValueOnRenderThread() != 0;
	const bool bDebug = bMask && CVarKBVEPostDebug.GetValueOnRenderThread() != 0;

	FScreenPassTexture Painted = SceneColor;
	const int32 Radius = FMath::Clamp(CVarKBVEPostRadius.GetValueOnRenderThread(), 0, 16);
	const float Strength = FMath::Clamp(CVarKBVEPostWatercolorStrength.GetValueOnRenderThread(), 0.0f, 1.0f);
	if (Radius > 0 && Strength > 0.0f && !bDebug)
	{
		Painted = AddPaintPasses(GraphBuilder, ShaderMap, SceneColor, Radius, Strength);
	}

	FScreenPassRenderTarget Output = Inputs.OverrideOutput;
	if (!Output.IsValid())
	{
		Output = FScreenPassRenderTarget::CreateFromInput(GraphBuilder, SceneColor, View.GetOverwriteLoadAction(), TEXT("KBVEPost.Output"));
	}

	// The stencil is at render resolution, while scene colour here may already be upscaled.
	const FIntRect StencilRect = KBVEPost::ViewRectIn(
		UE::FXRenderingUtils::GetRawViewRectUnsafe(View), CustomStencilSRV->Desc.Texture->Desc.Extent);
	const FScreenTransform ToStencil = FScreenTransform::ChangeRectFromTo(Output.ViewRect, StencilRect);

	FRHISamplerState* BilinearClamp = TStaticSamplerState<SF_Bilinear, AM_Clamp, AM_Clamp, AM_Clamp>::GetRHI();
	FKBVEPostCompositePS::FParameters* PassParameters = GraphBuilder.AllocParameters<FKBVEPostCompositePS::FParameters>();
	PassParameters->View = ViewParameters(SceneColor, Output.ViewRect);
	PassParameters->ColorTexture = Painted.Texture;
	PassParameters->ColorSampler = BilinearClamp;
	PassParameters->EdgeTexture = SceneColor.Texture;
	PassParameters->EdgeSampler = BilinearClamp;
	PassParameters->CustomStencilTexture = CustomStencilSRV;
	PassParameters->SvPositionToStencilScale = ToStencil.Scale;
	PassParameters->SvPositionToStencilBias = ToStencil.Bias;
	PassParameters->StencilMin = StencilRect.Min;
	PassParameters->StencilMax = StencilRect.Max - FIntPoint(1, 1);
	PassParameters->Bands = FMath::Max(2.0f, CVarKBVEPostBands.GetValueOnRenderThread());
	PassParameters->EdgeStrength = CVarKBVEPostEdgeStrength.GetValueOnRenderThread();
	PassParameters->EdgeThreshold = CVarKBVEPostEdgeThreshold.GetValueOnRenderThread();
	PassParameters->Saturation = CVarKBVEPostSaturation.GetValueOnRenderThread();
	PassParameters->Brightness = CVarKBVEPostBrightness.GetValueOnRenderThread();
	PassParameters->BandSoftness = FMath::Clamp(CVarKBVEPostBandSoftness.GetValueOnRenderThread(), 0.01f, 0.49f);
	PassParameters->DetailRecover = FMath::Max(0.0f, CVarKBVEPostDetailRecover.GetValueOnRenderThread());
	PassParameters->MaskEnable = bMask ? 1 : 0;
	PassParameters->DebugMask = bDebug ? 1 : 0;
	PassParameters->RenderTargets[0] = Output.GetRenderTargetBinding();

	TShaderMapRef<FKBVEPostCompositePS> PixelShader(ShaderMap);
	FPixelShaderUtils::AddFullscreenPass(GraphBuilder, ShaderMap, RDG_EVENT_NAME("KBVEPost.Composite"), PixelShader, PassParameters, Output.ViewRect);

	return FScreenPassTexture(Output);
}
