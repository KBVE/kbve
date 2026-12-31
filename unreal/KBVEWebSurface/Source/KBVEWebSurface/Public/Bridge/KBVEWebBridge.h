#pragma once

#include "CoreMinimal.h"
#include "UObject/Object.h"
#include "UObject/WeakObjectPtr.h"
#include "KBVEWebBridge.generated.h"

class UWebBrowser;

DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FKBVEWebBridgeMessage, FName, Channel, const FString&, Payload);

/** UE→JS pushes for one browser. Nothing binds Dispatch into the page yet, so JS→UE messages need the project to call it. */
UCLASS(BlueprintType)
class KBVEWEBSURFACE_API UKBVEWebBridge : public UObject
{
	GENERATED_BODY()

public:
	UPROPERTY(BlueprintAssignable, Category = "KBVE|WebSurface|Bridge")
	FKBVEWebBridgeMessage OnMessage;

	void BindTo(UWebBrowser* Browser, FName BindName);
	void UnbindFrom(UWebBrowser* Browser, FName BindName);

	/** Calls window.<BindName>.onPush(channel, payload) with both as strings. */
	UFUNCTION(BlueprintCallable, Category = "KBVE|WebSurface|Bridge")
	void Push(FName Channel, const FString& Payload);

	static FString BuildPushScript(FName BindName, FName Channel, const FString& Payload);

	/** A JS string literal that cannot close itself or the script around it. */
	static FString QuoteForScript(const FString& Value);

	UFUNCTION()
	void Dispatch(const FString& Channel, const FString& Payload);

private:
	TWeakObjectPtr<UWebBrowser> BoundBrowser;
	FName BoundName;
};
