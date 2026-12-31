#pragma once

#include "CoreMinimal.h"

/** Authenticated encryption (AES-256-GCM) of the session file, under a random key kept outside the project. */
namespace KBVESupabaseSessionSeal
{
	/** Encrypts Plain. Slug is authenticated with it, so a file opens only for the project that wrote it. */
	bool Seal(const TArray<uint8>& Key, const FString& Slug, const FString& Plain, TArray<uint8>& OutSealed);

	bool Open(const TArray<uint8>& Key, const FString& Slug, const TArray<uint8>& Sealed, FString& OutPlain);

	/** Whether the bytes claim to be a sealed file, as opposed to the plain JSON of an older plugin. */
	bool IsSealed(const TArray<uint8>& Bytes);

	/** The key in Path, made on first use and readable by this OS user only. */
	bool LoadOrCreateKey(const FString& Path, TArray<uint8>& OutKey);

	bool LoadKey(const FString& Path, TArray<uint8>& OutKey);

	/** In the OS user's settings directory, so a copied Saved directory carries no readable token. */
	FString GetKeyPath();
}
