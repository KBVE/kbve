#pragma once

#include "CoreMinimal.h"
#include "WebBrowser.h"
#include "KBVEWebBrowser.generated.h"

struct FWebNavigationRequest;

/** UWebBrowser that only navigates to URLs the plugin settings allow and never opens a popup window. */
UCLASS()
class KBVEWEBSURFACE_API UKBVEWebBrowser : public UWebBrowser
{
	GENERATED_BODY()

public:
	/** Fires on the game thread when the page finishes loading. */
	FSimpleMulticastDelegate OnPageLoaded;

	static bool IsNavigationAllowed(const FString& URL);

protected:
	virtual TSharedRef<SWidget> RebuildWidget() override;

private:
	bool HandleBeforeNavigation(const FString& URL, const FWebNavigationRequest& Request);
	bool HandleBeforePopup(FString URL, FString Frame);
	void HandleUrlChanged(const FText& Text);
	void HandleLoadCompleted();
};
