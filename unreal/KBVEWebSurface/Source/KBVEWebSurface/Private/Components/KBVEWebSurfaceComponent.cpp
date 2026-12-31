#include "Components/KBVEWebSurfaceComponent.h"

#include "KBVEWebSurface.h"
#include "Bridge/KBVEWebBridge.h"
#include "Bridge/KBVEWebChannels.h"
#include "Perf/KBVEWebLODManager.h"
#include "Settings/KBVEWebSurfaceSettings.h"
#include "Widgets/KBVEWebBrowser.h"
#include "Widgets/KBVEWebSurfaceUserWidget.h"
#include "Blueprint/UserWidget.h"
#include "Engine/World.h"
#include "GameFramework/PlayerController.h"
#include "Kismet/GameplayStatics.h"
#include "RenderingThread.h"

UKBVEWebSurfaceComponent::UKBVEWebSurfaceComponent()
{
	PrimaryComponentTick.bCanEverTick = true;
	MaxFrameRate = 30;
	bPauseWhenOffscreen = true;
	SnapshotDistance = 0.f;
	SnapshotWarmupSeconds = 1.0f;
	BridgeName = TEXT("kbveBridge");

	SetWidgetSpace(EWidgetSpace::World);
	SetDrawSize(FVector2D(1024.f, 768.f));
	SetPivot(FVector2D(0.5f, 0.5f));
	SetWidgetClass(UKBVEWebSurfaceUserWidget::StaticClass());
}

void UKBVEWebSurfaceComponent::BeginPlay()
{
	Super::BeginPlay();
	if (UWorld* World = GetWorld())
	{
		if (UKBVEWebLODManager* LOD = World->GetSubsystem<UKBVEWebLODManager>())
		{
			LOD->Register(this);
		}
	}
	if (!InitialURL.IsEmpty())
	{
		LoadURL(InitialURL);
	}
}

void UKBVEWebSurfaceComponent::EndPlay(const EEndPlayReason::Type Reason)
{
	if (UWorld* World = GetWorld())
	{
		if (UKBVEWebLODManager* LOD = World->GetSubsystem<UKBVEWebLODManager>())
		{
			LOD->Unregister(this);
		}
	}

	SetComponentTickEnabled(false);
	if (WebBrowser)
	{
		WebBrowser->OnPageLoaded.Remove(PageLoadedHandle);
	}
	AuthToken.Empty();
	Bridge = nullptr;
	WebBrowser = nullptr;

	FlushRenderingCommands();
	ReleaseResources();
	FlushRenderingCommands();

	Super::EndPlay(Reason);
}

void UKBVEWebSurfaceComponent::TickComponent(float DeltaTime, ELevelTick TickType, FActorComponentTickFunction* ThisTickFunction)
{
	Super::TickComponent(DeltaTime, TickType, ThisTickFunction);

	if (SnapshotDistance > 0.f)
	{
		const float Dist = DistanceToLocalViewer();
		if (Dist > 0.f && Dist > SnapshotDistance && State != EKBVEWebSurfaceState::Snapshot)
		{
			TransitionTo(EKBVEWebSurfaceState::Snapshot);
		}
		else if (Dist > 0.f && Dist <= SnapshotDistance && State == EKBVEWebSurfaceState::Snapshot)
		{
			TransitionTo(EKBVEWebSurfaceState::Live);
		}
	}

	if (State == EKBVEWebSurfaceState::Snapshot)
	{
		return;
	}

	if (ShouldPauseForOffscreen())
	{
		if (State != EKBVEWebSurfaceState::Paused)
		{
			TransitionTo(EKBVEWebSurfaceState::Paused);
		}
		return;
	}

	if (State == EKBVEWebSurfaceState::Paused || State == EKBVEWebSurfaceState::Inactive)
	{
		TransitionTo(EKBVEWebSurfaceState::Live);
	}

	// Skip snapshots until a page has been navigated and given time to spin up its
	// web-content process + first paint. Snapshotting a blank/not-ready WKWebView is
	// what makes macOS log "takeSnapshotWithConfiguration errored with NSError 1".
	if (!bHasLoadedURL)
	{
		return;
	}
	if (WarmupRemaining > 0.f)
	{
		WarmupRemaining -= DeltaTime;
		return;
	}

	const float FrameInterval = 1.f / FMath::Max(1, MaxFrameRate);
	RedrawAccumulator += DeltaTime;
	if (RedrawAccumulator >= FrameInterval)
	{
		RedrawAccumulator = 0.f;
		RequestRedraw();
	}
}

void UKBVEWebSurfaceComponent::LoadURL(const FString& URL)
{
	AuthToken.Empty();
	AuthTokenURL.Empty();
	Navigate(URL);
}

void UKBVEWebSurfaceComponent::LoadURLWithToken(const FString& URL, const FString& Token)
{
	AuthToken = Token;
	AuthTokenURL = URL;
	Navigate(URL);
}

void UKBVEWebSurfaceComponent::Navigate(const FString& URL)
{
	const UKBVEWebSurfaceSettings* Settings = GetDefault<UKBVEWebSurfaceSettings>();
	if (Settings && !Settings->IsURLAllowed(URL))
	{
		UE_LOG(LogKBVEWebSurface, Warning, TEXT("URL '%s' blocked by allowlist."), *URL);
		return;
	}
	if (UWebBrowser* Browser = ResolveBrowser())
	{
		EnsureBridge();
		Browser->LoadURL(URL);
		bHasLoadedURL = true;
		WarmupRemaining = SnapshotWarmupSeconds;
		RedrawAccumulator = 0.f;
	}
}

void UKBVEWebSurfaceComponent::HandlePageLoaded()
{
	if (AuthToken.IsEmpty() || !Bridge || !WebBrowser)
	{
		return;
	}
	const UKBVEWebSurfaceSettings* Settings = GetDefault<UKBVEWebSurfaceSettings>();
	const FString PageURL = WebBrowser->GetUrl();
	if (!Settings || !Settings->IsURLAllowed(PageURL) || !UKBVEWebSurfaceSettings::IsSameOrigin(PageURL, AuthTokenURL))
	{
		return;
	}
	Bridge->Push(KBVEWebChannels::AuthToken, AuthToken);
}

void UKBVEWebSurfaceComponent::ExecuteJavaScript(const FString& Script)
{
	if (UWebBrowser* Browser = ResolveBrowser())
	{
		Browser->ExecuteJavascript(Script);
	}
}

void UKBVEWebSurfaceComponent::Reload()
{
	Navigate(InitialURL);
}

UWebBrowser* UKBVEWebSurfaceComponent::GetWebBrowser()
{
	return ResolveBrowser();
}

UKBVEWebBrowser* UKBVEWebSurfaceComponent::ResolveBrowser()
{
	if (WebBrowser)
	{
		return WebBrowser;
	}
	if (UKBVEWebSurfaceUserWidget* HostWidget = Cast<UKBVEWebSurfaceUserWidget>(GetUserWidgetObject()))
	{
		WebBrowser = HostWidget->Browser;
	}
	if (WebBrowser)
	{
		PageLoadedHandle = WebBrowser->OnPageLoaded.AddUObject(this, &UKBVEWebSurfaceComponent::HandlePageLoaded);
	}
	return WebBrowser;
}

void UKBVEWebSurfaceComponent::EnsureBridge()
{
	if (!Bridge)
	{
		Bridge = NewObject<UKBVEWebBridge>(this);
	}
	if (WebBrowser && Bridge)
	{
		Bridge->BindTo(WebBrowser, BridgeName);
	}
}

void UKBVEWebSurfaceComponent::TransitionTo(EKBVEWebSurfaceState NewState)
{
	if (State == NewState)
	{
		return;
	}
	State = NewState;
	OnStateChanged.Broadcast(NewState);
}

float UKBVEWebSurfaceComponent::DistanceToLocalViewer() const
{
	const UWorld* World = GetWorld();
	if (!World)
	{
		return 0.f;
	}
	const APlayerController* PC = UGameplayStatics::GetPlayerController(World, 0);
	if (!PC)
	{
		return 0.f;
	}
	FVector ViewLoc;
	FRotator ViewRot;
	PC->GetPlayerViewPoint(ViewLoc, ViewRot);
	return FVector::Dist(ViewLoc, GetComponentLocation());
}

bool UKBVEWebSurfaceComponent::ShouldPauseForOffscreen() const
{
	if (!bPauseWhenOffscreen)
	{
		return false;
	}
	return !WasRecentlyRendered(0.5f);
}
