#pragma once

#include "CoreMinimal.h"
#include "Widgets/SCompoundWidget.h"
#include "Widgets/DeclarativeSyntaxSupport.h"
#include "Types/SlateEnums.h"

DECLARE_DELEGATE_RetVal(int32, FKBVEDevOverlayIntProvider);

class KBVEUI_API SKBVEDevOverlay : public SCompoundWidget
{
public:
	SLATE_BEGIN_ARGS(SKBVEDevOverlay) {}
		SLATE_EVENT(FKBVEDevOverlayIntProvider, EntityCountProvider)
		SLATE_EVENT(FKBVEDevOverlayIntProvider, PingProvider)
	SLATE_END_ARGS()

	void Construct(const FArguments& InArgs);

protected:
	virtual int32 OnPaint(
		const FPaintArgs& Args,
		const FGeometry& AllottedGeometry,
		const FSlateRect& MyCullingRect,
		FSlateWindowElementList& OutDrawElements,
		int32 LayerId,
		const FWidgetStyle& InWidgetStyle,
		bool bParentEnabled) const override;

private:
	EActiveTimerReturnType Sample(double InCurrentTime, float InDeltaTime);

	FKBVEDevOverlayIntProvider EntityCountProvider;
	FKBVEDevOverlayIntProvider PingProvider;

	double LastSampleSeconds = 0.0;
	uint64 LastSampleFrame   = 0;

	float AverageFPS  = 0.f;
	float AverageMS   = 0.f;
	int32 EntityCount = 0;
	int32 PingMs      = 0;
};
