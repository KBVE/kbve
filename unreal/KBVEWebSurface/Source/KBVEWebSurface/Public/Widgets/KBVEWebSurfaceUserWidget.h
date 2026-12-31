#pragma once

#include "CoreMinimal.h"
#include "Blueprint/UserWidget.h"
#include "KBVEWebSurfaceUserWidget.generated.h"

class UKBVEWebBrowser;

/** Code-only UMG widget that hosts a single UKBVEWebBrowser as its root. */
UCLASS()
class KBVEWEBSURFACE_API UKBVEWebSurfaceUserWidget : public UUserWidget
{
	GENERATED_BODY()

public:
	UPROPERTY(BlueprintReadOnly, Category = "KBVE|WebSurface", meta = (BindWidgetOptional))
	TObjectPtr<UKBVEWebBrowser> Browser;

protected:
	virtual TSharedRef<SWidget> RebuildWidget() override;
};
