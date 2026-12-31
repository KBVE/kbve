#include "KBVEUnr.h"

#include "Modules/ModuleManager.h"

THIRD_PARTY_INCLUDES_START
#include "unr.h"
THIRD_PARTY_INCLUDES_END

DEFINE_LOG_CATEGORY(LogKBVEUnr);

FString FKBVEUnr::Version()
{
	return FString(ANSI_TO_TCHAR(unr_version()));
}

int32 FKBVEUnr::Add(int32 A, int32 B)
{
	return unr_add(A, B);
}

uint64 FKBVEUnr::RuntimeProbe(uint32 N)
{
	return unr_runtime_probe(N);
}

IMPLEMENT_MODULE(FDefaultModuleImpl, KBVEUnr)
