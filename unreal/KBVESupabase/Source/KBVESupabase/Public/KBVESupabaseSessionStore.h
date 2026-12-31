#pragma once

#include "CoreMinimal.h"
#include "KBVESupabaseTypes.h"

/**
 * The signed-in session on disk, encrypted, at <Saved>/KBVESupabase/<ProjectSlug>.session.json.
 * Its key is per OS user and machine: a copy of the file alone does not open.
 */
class KBVESUPABASE_API FKBVESupabaseSessionStore
{
public:
	static FString GetSessionFilePath(const FString& ProjectSlug);

	static bool Save(const FString& ProjectSlug, const FKBVESupabaseSession& Session);
	static bool Load(const FString& ProjectSlug, FKBVESupabaseSession& OutSession);
	static bool Clear(const FString& ProjectSlug);
};
