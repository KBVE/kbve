#pragma once

#include "CoreMinimal.h"

DECLARE_MULTICAST_DELEGATE_OneParam(FOnKBVEAuthError, const FText& /*Message*/);

/**
 * The account backend behind KBVEUIAuth's widgets. Every sign-in or sign-up ends
 * in one of the three events; an OAuth sign-in may never end.
 */
class IKBVEAuthProvider
{
public:
	virtual ~IKBVEAuthProvider() = default;

	virtual void SignInWithPassword(const FString& Email, const FString& Password) = 0;
	virtual void SignUpWithPassword(const FString& Email, const FString& Password) = 0;
	virtual void SignInAsGuest() = 0;

	/** Provider is a lower-case name such as "discord". */
	virtual void StartOAuthSignIn(FName Provider) = 0;
	virtual void CancelOAuthSignIn() = 0;
	virtual void SignOut() = 0;

	FSimpleMulticastDelegate OnSignedIn;
	FOnKBVEAuthError OnError;

	/** A sign-up was accepted but gives no session until its email is confirmed. */
	FSimpleMulticastDelegate OnSignUpUnconfirmed;
};
