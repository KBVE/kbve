#include "UEDevOpsCrashMarker.h"
#include "HAL/FileManager.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"

FString UEDevOpsCrashMarker::DefaultPath()
{
	return FPaths::Combine(FPaths::ProjectSavedDir(), TEXT("UEDevOps"), TEXT("PendingCrash.txt"));
}

bool UEDevOpsCrashMarker::Write(const FString& Path, const FString& SessionId, const FString& Timestamp)
{
	IFileManager::Get().MakeDirectory(*FPaths::GetPath(Path), true);
	return FFileHelper::SaveStringToFile(SessionId + TEXT("\n") + Timestamp, *Path,
		FFileHelper::EEncodingOptions::ForceUTF8WithoutBOM);
}

bool UEDevOpsCrashMarker::Take(const FString& Path, FString& OutSessionId, FString& OutTimestamp)
{
	if (!FPaths::FileExists(Path))
	{
		return false;
	}

	FString Body;
	const bool bLoaded = FFileHelper::LoadFileToString(Body, *Path);
	IFileManager::Get().Delete(*Path, false, true);
	if (!bLoaded)
	{
		return false;
	}

	TArray<FString> Lines;
	Body.ParseIntoArrayLines(Lines);
	if (Lines.Num() < 2)
	{
		return false;
	}

	OutSessionId = Lines[0];
	OutTimestamp = Lines[1];
	return true;
}
