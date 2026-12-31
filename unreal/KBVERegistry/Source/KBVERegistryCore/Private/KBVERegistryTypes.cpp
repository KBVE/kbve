#include "KBVERegistryTypes.h"

FString FKBVERegistryUlid::ToString() const
{
	FString Text;
	if (!IsValid())
	{
		return Text;
	}
	static const char* Alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
	// 26 characters carry 130 bits, so the first is led by two that are zero.
	for (int32 Char = 0; Char < 26; ++Char)
	{
		int32 Index = 0;
		for (int32 Bit = Char * 5 - 2; Bit < Char * 5 + 3; ++Bit)
		{
			const int32 Set = Bit < 0 ? 0 : (Value[Bit / 8] >> (7 - Bit % 8)) & 1;
			Index = Index * 2 + Set;
		}
		Text.AppendChar(static_cast<TCHAR>(Alphabet[Index]));
	}
	return Text;
}
