#include "Bridge/KBVEWebBridge.h"

#include "WebBrowser.h"

void UKBVEWebBridge::BindTo(UWebBrowser* Browser, FName BindName)
{
	if (!Browser || BindName.IsNone())
	{
		return;
	}
	if (BoundBrowser.IsValid() && BoundBrowser.Get() == Browser && BoundName == BindName)
	{
		return;
	}
	BoundBrowser = Browser;
	BoundName = BindName;
}

void UKBVEWebBridge::UnbindFrom(UWebBrowser* Browser, FName BindName)
{
	if (!Browser || BindName.IsNone())
	{
		return;
	}
	if (BoundBrowser.Get() == Browser && BoundName == BindName)
	{
		BoundBrowser = nullptr;
		BoundName = NAME_None;
	}
}

void UKBVEWebBridge::Push(FName Channel, const FString& Payload)
{
	UWebBrowser* Browser = BoundBrowser.Get();
	if (!Browser || BoundName.IsNone())
	{
		return;
	}
	Browser->ExecuteJavascript(BuildPushScript(BoundName, Channel, Payload));
}

FString UKBVEWebBridge::BuildPushScript(FName BindName, FName Channel, const FString& Payload)
{
	return FString::Printf(
		TEXT("(function(b){if(b&&typeof b.onPush==='function'){b.onPush(%s,%s);}})(window[%s]);"),
		*QuoteForScript(Channel.ToString()),
		*QuoteForScript(Payload),
		*QuoteForScript(BindName.ToString()));
}

FString UKBVEWebBridge::QuoteForScript(const FString& Value)
{
	FString Out;
	Out.Reserve(Value.Len() + 2);
	Out.AppendChar(TEXT('"'));
	for (const TCHAR C : Value)
	{
		switch (C)
		{
		case TEXT('"'): Out += TEXT("\\\""); break;
		case TEXT('\\'): Out += TEXT("\\\\"); break;
		case TEXT('\n'): Out += TEXT("\\n"); break;
		case TEXT('\r'): Out += TEXT("\\r"); break;
		case TEXT('\t'): Out += TEXT("\\t"); break;
		default:
			if (C < 0x20 || C == 0x7F || C == TEXT('<') || C == TEXT('>') || C == TEXT('&') || C == TEXT('\'')
				|| C == 0x2028 || C == 0x2029)
			{
				Out += FString::Printf(TEXT("\\u%04x"), static_cast<uint32>(C));
			}
			else
			{
				Out.AppendChar(C);
			}
		}
	}
	Out.AppendChar(TEXT('"'));
	return Out;
}

void UKBVEWebBridge::Dispatch(const FString& Channel, const FString& Payload)
{
	OnMessage.Broadcast(FName(*Channel), Payload);
}
