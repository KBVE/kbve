#pragma once

#include "CoreMinimal.h"

/** Where SKBVEChatPanel sends what is typed. A call returns false when nothing was sent. */
class IKBVEChatClient
{
public:
	virtual ~IKBVEChatClient() = default;

	virtual void Connect() = 0;
	virtual void Disconnect() = 0;
	virtual bool JoinChannel(const FString& Channel) = 0;
	virtual bool PartChannel(const FString& Channel, const FString& Reason) = 0;

	/** Target is a channel or a nick. */
	virtual bool SendPrivMsg(const FString& Target, const FString& Body) = 0;
	virtual bool SendRawLine(const FString& Line) = 0;

	/** The signed-in user's name, or empty. */
	virtual FString GetDisplayName() const = 0;
};
