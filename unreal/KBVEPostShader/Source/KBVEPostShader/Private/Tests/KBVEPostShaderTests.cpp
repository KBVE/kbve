#if WITH_DEV_AUTOMATION_TESTS

#include "HAL/IConsoleManager.h"
#include "KBVEPostRects.h"
#include "KBVEPostShaderSettings.h"
#include "Misc/AutomationTest.h"
#include "UObject/UnrealType.h"

IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEPostViewRectTest,
	"KBVE.PostShader.ViewRect",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEPostViewRectTest::RunTest(const FString& Parameters)
{
	const FIntRect RightHalf(960, 0, 1920, 1080);
	TestTrue("a view inside the texture is kept", KBVEPost::ViewRectIn(RightHalf, FIntPoint(1920, 1080)) == RightHalf);
	TestTrue("the 1x1 dummy is read whole",
		KBVEPost::ViewRectIn(RightHalf, FIntPoint(1, 1)) == FIntRect(0, 0, 1, 1));
	TestTrue("an empty view reads the whole texture",
		KBVEPost::ViewRectIn(FIntRect(), FIntPoint(64, 32)) == FIntRect(0, 0, 64, 32));
	return true;
}

#if WITH_EDITOR
IMPLEMENT_SIMPLE_AUTOMATION_TEST(
	FKBVEPostSettingsTest,
	"KBVE.PostShader.Settings",
	EAutomationTestFlags::EditorContext | EAutomationTestFlags::EngineFilter)

bool FKBVEPostSettingsTest::RunTest(const FString& Parameters)
{
	int32 Backed = 0;
	for (TFieldIterator<FProperty> It(UKBVEPostShaderSettings::StaticClass(), EFieldIterationFlags::None); It; ++It)
	{
		const FString Name = It->GetMetaData(TEXT("ConsoleVariable"));
		TestNotNull(*FString::Printf(TEXT("%s names a console variable"), *It->GetName()),
			IConsoleManager::Get().FindConsoleVariable(*Name));
		++Backed;
	}
	TestEqual("every setting was looked at", Backed, 11);
	return true;
}
#endif

#endif
