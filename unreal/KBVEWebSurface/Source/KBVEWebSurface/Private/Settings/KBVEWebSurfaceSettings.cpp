#include "Settings/KBVEWebSurfaceSettings.h"

#include "KBVEWebSurface.h"

namespace
{
	bool IsAsciiDigit(TCHAR C)
	{
		return C >= TEXT('0') && C <= TEXT('9');
	}

	bool IsHostChar(TCHAR C)
	{
		return IsAsciiDigit(C)
			|| (C >= TEXT('a') && C <= TEXT('z'))
			|| (C >= TEXT('A') && C <= TEXT('Z'))
			|| C == TEXT('-')
			|| C == TEXT('.');
	}

	int32 HexValue(TCHAR C)
	{
		if (IsAsciiDigit(C))
		{
			return C - TEXT('0');
		}
		if (C >= TEXT('a') && C <= TEXT('f'))
		{
			return C - TEXT('a') + 10;
		}
		if (C >= TEXT('A') && C <= TEXT('F'))
		{
			return C - TEXT('A') + 10;
		}
		return -1;
	}

	// Decodes printable ASCII escapes, %2F and %5C included: a denylist that over-blocks is safe, and some servers decode them before routing.
	FString NormalizePath(const FString& RawPath)
	{
		FString Decoded;
		Decoded.Reserve(RawPath.Len());
		for (int32 i = 0; i < RawPath.Len(); ++i)
		{
			if (RawPath[i] == TEXT('%') && i + 2 < RawPath.Len())
			{
				const int32 Hi = HexValue(RawPath[i + 1]);
				const int32 Lo = HexValue(RawPath[i + 2]);
				const int32 Value = Hi * 16 + Lo;
				if (Hi >= 0 && Lo >= 0 && Value > 0x20 && Value < 0x7F)
				{
					Decoded.AppendChar(static_cast<TCHAR>(Value));
					i += 2;
					continue;
				}
			}
			Decoded.AppendChar(RawPath[i]);
		}

		TArray<FString> Segments;
		bool bTrailingSlash = false;
		FString Segment;
		for (int32 i = 0; i <= Decoded.Len(); ++i)
		{
			const bool bEnd = i == Decoded.Len();
			if (!bEnd && Decoded[i] != TEXT('/') && Decoded[i] != TEXT('\\'))
			{
				Segment.AppendChar(Decoded[i]);
				continue;
			}
			if (Segment == TEXT(".."))
			{
				if (Segments.Num() > 0)
				{
					Segments.Pop();
				}
				bTrailingSlash = true;
			}
			else if (Segment == TEXT("."))
			{
				bTrailingSlash = true;
			}
			else if (!Segment.IsEmpty())
			{
				Segments.Add(Segment);
				bTrailingSlash = !bEnd;
			}
			else if (!bEnd)
			{
				bTrailingSlash = true;
			}
			Segment.Reset();
		}

		FString Path = TEXT("/") + FString::Join(Segments, TEXT("/"));
		if (bTrailingSlash && Segments.Num() > 0)
		{
			Path.AppendChar(TEXT('/'));
		}
		return Path;
	}

	// Fails on anything a browser might read differently (userinfo, IPv6, percent-encoding, IDN).
	// OutCanonical lowercases scheme and host, drops a default port and normalizes the path, as a browser or server does.
	bool ParseHttpURL(const FString& URL, FString& OutHost, FString& OutCanonical)
	{
		const int32 SchemeEnd = URL.Find(TEXT("://"), ESearchCase::CaseSensitive);
		if (SchemeEnd == INDEX_NONE)
		{
			return false;
		}
		const FString Scheme = URL.Left(SchemeEnd);
		if (!Scheme.Equals(TEXT("http"), ESearchCase::IgnoreCase) && !Scheme.Equals(TEXT("https"), ESearchCase::IgnoreCase))
		{
			return false;
		}

		const FString Rest = URL.Mid(SchemeEnd + 3);
		int32 AuthorityEnd = Rest.Len();
		for (int32 i = 0; i < Rest.Len(); ++i)
		{
			const TCHAR C = Rest[i];
			if (C == TEXT('/') || C == TEXT('\\') || C == TEXT('?') || C == TEXT('#'))
			{
				AuthorityEnd = i;
				break;
			}
		}
		FString Host = Rest.Left(AuthorityEnd);

		FString Port;
		int32 PortStart = INDEX_NONE;
		if (Host.FindLastChar(TEXT(':'), PortStart))
		{
			for (int32 i = PortStart + 1; i < Host.Len(); ++i)
			{
				if (!IsAsciiDigit(Host[i]))
				{
					return false;
				}
			}
			Port = Host.Mid(PortStart + 1);
			Host = Host.Left(PortStart);
		}
		while (Port.Len() > 1 && Port[0] == TEXT('0'))
		{
			Port.RemoveAt(0);
		}
		const FString LowerScheme = Scheme.ToLower();
		if (Port == (LowerScheme == TEXT("https") ? TEXT("443") : TEXT("80")))
		{
			Port.Reset();
		}

		if (Host.IsEmpty())
		{
			return false;
		}
		for (int32 i = 0; i < Host.Len(); ++i)
		{
			if (!IsHostChar(Host[i]))
			{
				return false;
			}
		}
		int32 PathEnd = Rest.Len();
		for (int32 i = AuthorityEnd; i < Rest.Len(); ++i)
		{
			if (Rest[i] == TEXT('?') || Rest[i] == TEXT('#'))
			{
				PathEnd = i;
				break;
			}
		}
		OutHost = Host;
		OutCanonical = LowerScheme + TEXT("://") + Host.ToLower() + (Port.IsEmpty() ? FString() : TEXT(":") + Port)
			+ NormalizePath(Rest.Mid(AuthorityEnd, PathEnd - AuthorityEnd)) + Rest.Mid(PathEnd);
		return true;
	}

	// The canonical path always starts with '/', so the origin is everything before it.
	bool ParseOrigin(const FString& URL, FString& OutOrigin)
	{
		FString Host;
		FString Canonical;
		if (!ParseHttpURL(URL, Host, Canonical))
		{
			return false;
		}
		const int32 AuthorityStart = Canonical.Find(TEXT("://"), ESearchCase::CaseSensitive) + 3;
		OutOrigin = Canonical.Left(Canonical.Find(TEXT("/"), ESearchCase::CaseSensitive, ESearchDir::FromStart, AuthorityStart));
		return true;
	}

	bool HasPath(const FString& URL)
	{
		const int32 SchemeEnd = URL.Find(TEXT("://"), ESearchCase::CaseSensitive);
		for (int32 i = SchemeEnd + 3; i < URL.Len(); ++i)
		{
			const TCHAR C = URL[i];
			if (C == TEXT('/') || C == TEXT('\\') || C == TEXT('?') || C == TEXT('#'))
			{
				return true;
			}
		}
		return false;
	}

	// An entry with no path stays a prefix of the authority, so `https://kbve` still covers kbve.com and a trailing ':' still covers explicit ports.
	bool IsBlockedBy(const FString& Blocked, const FString& URL, const FString& Canonical)
	{
		FString BlockedHost;
		FString BlockedCanonical;
		if (!ParseHttpURL(Blocked, BlockedHost, BlockedCanonical))
		{
			return !Blocked.IsEmpty() && Canonical.StartsWith(Blocked, ESearchCase::IgnoreCase);
		}
		if (HasPath(Blocked))
		{
			return Canonical.StartsWith(BlockedCanonical, ESearchCase::IgnoreCase);
		}
		BlockedCanonical.RemoveFromEnd(TEXT("/"));
		if (Blocked.EndsWith(TEXT(":")))
		{
			BlockedCanonical.AppendChar(TEXT(':'));
		}
		return Canonical.StartsWith(BlockedCanonical, ESearchCase::IgnoreCase) || URL.StartsWith(Blocked, ESearchCase::IgnoreCase);
	}
}

bool UKBVEWebSurfaceSettings::IsURLAllowed(const FString& URL) const
{
	if (AllowedURLPrefixes.Num() > 0)
	{
		UE_LOG(LogKBVEWebSurface, Warning, TEXT("AllowedURLPrefixes is ignored; list hosts in AllowedHosts."));
	}

	FString Host;
	FString Canonical;
	if (!ParseHttpURL(URL, Host, Canonical))
	{
		return false;
	}

	// Path case is ignored too: a denylist that over-blocks is safe, one a case-insensitive server walks around is not.
	for (const FString& Blocked : BlockedURLPrefixes)
	{
		if (IsBlockedBy(Blocked, URL, Canonical))
		{
			return false;
		}
	}
	for (const FString& Allowed : AllowedHosts)
	{
		const FString Entry = Allowed.TrimStartAndEnd();
		if (Entry.IsEmpty())
		{
			continue;
		}
		if (Host.Equals(Entry, ESearchCase::IgnoreCase) || Host.EndsWith(TEXT(".") + Entry, ESearchCase::IgnoreCase))
		{
			return true;
		}
	}
	return false;
}

bool UKBVEWebSurfaceSettings::IsSameOrigin(const FString& A, const FString& B)
{
	FString OriginA;
	FString OriginB;
	return ParseOrigin(A, OriginA) && ParseOrigin(B, OriginB) && OriginA.Equals(OriginB, ESearchCase::CaseSensitive);
}
