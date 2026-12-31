#pragma once

#include "CoreMinimal.h"

namespace UEDevOpsLogFilter
{
	constexpr int32 MaxMessageLength = 1024;

	/** LogUEDevOps and LogHttp are always dropped: capturing them feeds the telemetry POST back into itself. */
	inline bool ShouldCapture(const FName& Category, const TArray<FName>& Excluded)
	{
		static const FName OwnCategory(TEXT("LogUEDevOps"));
		static const FName HttpCategory(TEXT("LogHttp"));
		return Category != OwnCategory && Category != HttpCategory && !Excluded.Contains(Category);
	}

	namespace Detail
	{
		inline bool IsEmailLocal(TCHAR C)
		{
			return FChar::IsAlnum(C) || C == TEXT('.') || C == TEXT('_') || C == TEXT('%') || C == TEXT('+') || C == TEXT('-');
		}

		inline bool IsDomain(TCHAR C)
		{
			return FChar::IsAlnum(C) || C == TEXT('.') || C == TEXT('-');
		}

		inline bool EndsName(TCHAR C)
		{
			return C == TEXT('/') || C == TEXT('\\') || C == TEXT('"') || C == TEXT('\'') || FChar::IsWhitespace(C);
		}

		inline FString ScrubEmails(const FString& In)
		{
			FString Out;
			Out.Reserve(In.Len());
			int32 Copied = 0;
			for (int32 At = 0; At < In.Len(); ++At)
			{
				if (In[At] != TEXT('@'))
				{
					continue;
				}

				int32 L = At;
				while (L > Copied && IsEmailLocal(In[L - 1]))
				{
					--L;
				}
				int32 R = At + 1;
				while (R < In.Len() && IsDomain(In[R]))
				{
					++R;
				}
				while (R > At + 1 && In[R - 1] == TEXT('.'))
				{
					--R;
				}

				bool bDot = false;
				for (int32 I = At + 1; I < R; ++I)
				{
					bDot |= In[I] == TEXT('.');
				}
				if (L == At || !bDot)
				{
					continue;
				}

				Out += In.Mid(Copied, L - Copied);
				Out += TEXT("<email>");
				Copied = R;
				At = R - 1;
			}
			Out += In.Mid(Copied);
			return Out;
		}

		inline FString ScrubHomeDirs(const FString& In)
		{
			static const TCHAR* Markers[] = {TEXT("/Users/"), TEXT("\\Users\\"), TEXT("/home/")};

			FString Out;
			Out.Reserve(In.Len());
			int32 Copied = 0;
			for (int32 I = 0; I < In.Len(); ++I)
			{
				for (const TCHAR* Marker : Markers)
				{
					const int32 MarkerLen = FCString::Strlen(Marker);
					if (I + MarkerLen > In.Len() || FCString::Strnicmp(*In + I, Marker, MarkerLen) != 0)
					{
						continue;
					}

					const int32 Start = I + MarkerLen;
					int32 End = Start;
					while (End < In.Len() && !EndsName(In[End]))
					{
						++End;
					}
					if (End > Start)
					{
						Out += In.Mid(Copied, Start - Copied);
						Out += TEXT("<user>");
						Copied = End;
					}
					I = End - 1;
					break;
				}
			}
			Out += In.Mid(Copied);
			return Out;
		}

		/** Length of a dotted IPv4 address at In[Start], or 0. */
		inline int32 MatchIpv4(const FString& In, int32 Start)
		{
			int32 I = Start;
			for (int32 Group = 0; Group < 4; ++Group)
			{
				if (Group > 0)
				{
					if (I >= In.Len() || In[I] != TEXT('.'))
					{
						return 0;
					}
					++I;
				}
				int32 Value = 0;
				int32 Digits = 0;
				while (I < In.Len() && FChar::IsDigit(In[I]) && Digits < 3)
				{
					Value = Value * 10 + (In[I] - TEXT('0'));
					++Digits;
					++I;
				}
				if (Digits == 0 || Value > 255)
				{
					return 0;
				}
			}
			if (I < In.Len() && (FChar::IsAlnum(In[I]) || (In[I] == TEXT('.') && I + 1 < In.Len() && FChar::IsDigit(In[I + 1]))))
			{
				return 0;
			}
			return I - Start;
		}

		inline FString ScrubIpv4(const FString& In)
		{
			FString Out;
			Out.Reserve(In.Len());
			int32 Copied = 0;
			for (int32 I = 0; I < In.Len(); ++I)
			{
				if (!FChar::IsDigit(In[I]) || (I > 0 && (FChar::IsAlnum(In[I - 1]) || In[I - 1] == TEXT('.'))))
				{
					continue;
				}
				const int32 Len = MatchIpv4(In, I);
				if (Len == 0)
				{
					continue;
				}
				Out += In.Mid(Copied, I - Copied);
				Out += TEXT("<ip>");
				Copied = I + Len;
				I = Copied - 1;
			}
			Out += In.Mid(Copied);
			return Out;
		}
	}

	/** Replaces email addresses, the user name in home paths and IPv4 addresses, then caps the length. */
	inline FString Scrub(const FString& Message)
	{
		FString Out = Detail::ScrubIpv4(Detail::ScrubHomeDirs(Detail::ScrubEmails(Message)));
		if (Out.Len() > MaxMessageLength)
		{
			Out.LeftInline(MaxMessageLength);
			Out += TEXT("...");
		}
		return Out;
	}
}
