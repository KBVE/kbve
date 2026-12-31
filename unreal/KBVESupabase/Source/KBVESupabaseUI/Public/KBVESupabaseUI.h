#pragma once

#include "CoreMinimal.h"
#include "IKBVEAuthProvider.h"
#include "IKBVEChatClient.h"

class UKBVESupabaseSubsystem;

/** The Supabase subsystem as the backend of KBVEUIAuth's and KBVEUIChat's widgets. */
namespace KBVESupabaseUI
{
	KBVESUPABASEUI_API TSharedRef<IKBVEAuthProvider> MakeAuthProvider(UKBVESupabaseSubsystem* Subsystem);
	KBVESUPABASEUI_API TSharedRef<IKBVEChatClient> MakeChatClient(UKBVESupabaseSubsystem* Subsystem);
}
