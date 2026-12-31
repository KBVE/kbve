#include "Widgets/KBVEWebBrowser.h"

#include "KBVEWebSurface.h"
#include "Settings/KBVEWebSurfaceSettings.h"
#include "Async/Async.h"
#include "IWebBrowserWindow.h"
#include "SWebBrowser.h"

namespace
{
	const TCHAR* BlankPage = TEXT("about:blank");
}

bool UKBVEWebBrowser::IsNavigationAllowed(const FString& URL)
{
	if (URL.Equals(BlankPage, ESearchCase::IgnoreCase))
	{
		return true;
	}
	const UKBVEWebSurfaceSettings* Settings = GetDefault<UKBVEWebSurfaceSettings>();
	return Settings && Settings->IsURLAllowed(URL);
}

TSharedRef<SWidget> UKBVEWebBrowser::RebuildWidget()
{
	if (IsDesignTime())
	{
		return Super::RebuildWidget();
	}

	WebBrowserWidget = SNew(SWebBrowser)
		.InitialURL(InitialURL)
		.ShowControls(false)
		.SupportsTransparency(bSupportsTransparency)
		.OnBeforeNavigation(SWebBrowser::FOnBeforeBrowse::CreateUObject(this, &UKBVEWebBrowser::HandleBeforeNavigation))
		.OnBeforePopup(FOnBeforePopupDelegate::CreateUObject(this, &UKBVEWebBrowser::HandleBeforePopup))
		.OnUrlChanged(FOnTextChanged::CreateUObject(this, &UKBVEWebBrowser::HandleUrlChanged))
		.OnLoadCompleted(FSimpleDelegate::CreateUObject(this, &UKBVEWebBrowser::HandleLoadCompleted))
		.OnConsoleMessage(FOnConsoleMessageDelegate::CreateUObject(this, &UKBVEWebBrowser::HandleOnConsoleMessage));

	return WebBrowserWidget.ToSharedRef();
}

bool UKBVEWebBrowser::HandleBeforeNavigation(const FString& URL, const FWebNavigationRequest& Request)
{
	if (IsNavigationAllowed(URL))
	{
		return false;
	}
	UE_LOG(LogKBVEWebSurface, Warning, TEXT("Navigation to '%s' blocked by allowlist."), *URL);
	return true;
}

// May run off the game thread; the allowed URL is loaded in place rather than in a new window.
bool UKBVEWebBrowser::HandleBeforePopup(FString URL, FString Frame)
{
	HandleOnBeforePopup(URL, Frame);
	const UKBVEWebSurfaceSettings* Settings = GetDefault<UKBVEWebSurfaceSettings>();
	if (!Settings || !Settings->IsURLAllowed(URL))
	{
		UE_LOG(LogKBVEWebSurface, Warning, TEXT("Popup to '%s' blocked by allowlist."), *URL);
		return true;
	}
	TWeakObjectPtr<UKBVEWebBrowser> WeakThis(this);
	AsyncTask(ENamedThreads::GameThread, [WeakThis, URL]()
	{
		if (UKBVEWebBrowser* Browser = WeakThis.Get())
		{
			Browser->LoadURL(URL);
		}
	});
	return true;
}

// Backstop for a backend that does not report navigations before they happen.
void UKBVEWebBrowser::HandleUrlChanged(const FText& Text)
{
	HandleOnUrlChanged(Text);
	const FString URL = Text.ToString();
	if (!URL.IsEmpty() && !IsNavigationAllowed(URL))
	{
		UE_LOG(LogKBVEWebSurface, Warning, TEXT("Page at '%s' is outside the allowlist; unloading it."), *URL);
		LoadURL(BlankPage);
	}
}

void UKBVEWebBrowser::HandleLoadCompleted()
{
	if (IsInGameThread())
	{
		OnPageLoaded.Broadcast();
		return;
	}
	TWeakObjectPtr<UKBVEWebBrowser> WeakThis(this);
	AsyncTask(ENamedThreads::GameThread, [WeakThis]()
	{
		if (UKBVEWebBrowser* Browser = WeakThis.Get())
		{
			Browser->OnPageLoaded.Broadcast();
		}
	});
}
