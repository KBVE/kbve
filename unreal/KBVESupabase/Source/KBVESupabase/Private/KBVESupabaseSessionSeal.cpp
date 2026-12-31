#include "KBVESupabaseSessionSeal.h"
#include "HAL/FileManager.h"
#include "HAL/PlatformProcess.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"

// OpenSSL declares a type named UI, which is a namespace in CoreUObject.
#define UI UI_ST
THIRD_PARTY_INCLUDES_START
#include <openssl/evp.h>
#include <openssl/rand.h>
THIRD_PARTY_INCLUDES_END
#undef UI

#if PLATFORM_MAC || PLATFORM_UNIX
#include <sys/stat.h>
#endif

namespace KBVESupabaseSessionSeal
{
	// File layout: magic, nonce, tag, ciphertext.
	constexpr uint8 Magic[] = { 'K', 'B', 'S', '1' };
	constexpr int32 MagicSize = sizeof(Magic);
	constexpr int32 KeySize = 32;
	constexpr int32 NonceSize = 12;
	constexpr int32 TagSize = 16;
	constexpr int32 HeaderSize = MagicSize + NonceSize + TagSize;

	struct FCipher
	{
		EVP_CIPHER_CTX* Ctx = EVP_CIPHER_CTX_new();
		~FCipher() { EVP_CIPHER_CTX_free(Ctx); }
	};

	bool RestrictToUser(const FString& Path, bool bDirectory)
	{
#if PLATFORM_MAC || PLATFORM_UNIX
		return chmod(TCHAR_TO_UTF8(*FPaths::ConvertRelativePathToFull(Path)), bDirectory ? 0700 : 0600) == 0;
#else
		return true;
#endif
	}

	bool Seal(const TArray<uint8>& Key, const FString& Slug, const FString& Plain, TArray<uint8>& OutSealed)
	{
		OutSealed.Reset();
		FCipher Cipher;
		if (Key.Num() != KeySize || !Cipher.Ctx)
		{
			return false;
		}

		const FTCHARToUTF8 Aad(*Slug);
		const FTCHARToUTF8 Text(*Plain);
		TArray<uint8> Out;
		Out.SetNumZeroed(HeaderSize + Text.Length());
		FMemory::Memcpy(Out.GetData(), Magic, MagicSize);
		uint8* Nonce = Out.GetData() + MagicSize;
		uint8* Tag = Nonce + NonceSize;
		uint8* Body = Tag + TagSize;

		int32 Written = 0;
		int32 Tail = 0;
		const bool bOk = RAND_bytes(Nonce, NonceSize) == 1
			&& EVP_EncryptInit_ex(Cipher.Ctx, EVP_aes_256_gcm(), nullptr, Key.GetData(), Nonce) == 1
			&& EVP_EncryptUpdate(Cipher.Ctx, nullptr, &Written, reinterpret_cast<const uint8*>(Aad.Get()), Aad.Length()) == 1
			&& EVP_EncryptUpdate(Cipher.Ctx, Body, &Written, reinterpret_cast<const uint8*>(Text.Get()), Text.Length()) == 1
			&& EVP_EncryptFinal_ex(Cipher.Ctx, Body + Written, &Tail) == 1
			&& EVP_CIPHER_CTX_ctrl(Cipher.Ctx, EVP_CTRL_GCM_GET_TAG, TagSize, Tag) == 1;
		if (!bOk)
		{
			return false;
		}
		OutSealed = MoveTemp(Out);
		return true;
	}

	bool Open(const TArray<uint8>& Key, const FString& Slug, const TArray<uint8>& Sealed, FString& OutPlain)
	{
		OutPlain.Reset();
		FCipher Cipher;
		if (Key.Num() != KeySize || !Cipher.Ctx || !IsSealed(Sealed) || Sealed.Num() <= HeaderSize)
		{
			return false;
		}

		const FTCHARToUTF8 Aad(*Slug);
		const uint8* Nonce = Sealed.GetData() + MagicSize;
		const uint8* Tag = Nonce + NonceSize;
		const uint8* Body = Tag + TagSize;
		const int32 BodySize = Sealed.Num() - HeaderSize;

		TArray<uint8> Plain;
		Plain.SetNumZeroed(BodySize);
		int32 Written = 0;
		int32 Tail = 0;
		const bool bOk = EVP_DecryptInit_ex(Cipher.Ctx, EVP_aes_256_gcm(), nullptr, Key.GetData(), Nonce) == 1
			&& EVP_DecryptUpdate(Cipher.Ctx, nullptr, &Written, reinterpret_cast<const uint8*>(Aad.Get()), Aad.Length()) == 1
			&& EVP_DecryptUpdate(Cipher.Ctx, Plain.GetData(), &Written, Body, BodySize) == 1
			&& EVP_CIPHER_CTX_ctrl(Cipher.Ctx, EVP_CTRL_GCM_SET_TAG, TagSize, const_cast<uint8*>(Tag)) == 1
			&& EVP_DecryptFinal_ex(Cipher.Ctx, Plain.GetData() + Written, &Tail) == 1;
		if (!bOk)
		{
			return false;
		}
		const FUTF8ToTCHAR Text(reinterpret_cast<const ANSICHAR*>(Plain.GetData()), BodySize);
		OutPlain = FString(Text.Length(), Text.Get());
		return true;
	}

	bool IsSealed(const TArray<uint8>& Bytes)
	{
		return Bytes.Num() >= MagicSize && FMemory::Memcmp(Bytes.GetData(), Magic, MagicSize) == 0;
	}

	bool LoadKey(const FString& Path, TArray<uint8>& OutKey)
	{
		return FFileHelper::LoadFileToArray(OutKey, *Path, FILEREAD_Silent) && OutKey.Num() == KeySize;
	}

	bool LoadOrCreateKey(const FString& Path, TArray<uint8>& OutKey)
	{
		if (LoadKey(Path, OutKey))
		{
			return true;
		}

		const FString Dir = FPaths::GetPath(Path);
		OutKey.SetNumZeroed(KeySize);
		return RAND_bytes(OutKey.GetData(), KeySize) == 1
			&& IFileManager::Get().MakeDirectory(*Dir, true)
			&& RestrictToUser(Dir, true)
			&& FFileHelper::SaveArrayToFile(OutKey, *Path)
			&& RestrictToUser(Path, false);
	}

	FString GetKeyPath()
	{
		return FPaths::Combine(FPlatformProcess::UserSettingsDir(), TEXT("KBVESupabase"), TEXT("session.key"));
	}
}
