#pragma once

#include "CoreMinimal.h"
#include "Templates/Function.h"

/** Lets one token refresh run at a time; everyone else who needs it waits for its answer. */
class FKBVESupabaseRefreshGate
{
public:
	using FWaiter = TFunction<void(bool /*bRefreshed*/)>;

	/** The ticket of a refresh the caller must now send, or 0 when one with this token is already out. */
	uint32 Begin(const FString& InToken, FWaiter Waiter)
	{
		if (bInFlight && Token.Equals(InToken, ESearchCase::CaseSensitive))
		{
			if (Waiter)
			{
				Waiters.Add(MoveTemp(Waiter));
			}
			return 0;
		}

		const TArray<FWaiter> Superseded = Finish();
		Token = InToken;
		bInFlight = true;
		const uint32 Mine = ++Ticket;
		if (Waiter)
		{
			Waiters.Add(MoveTemp(Waiter));
		}
		for (const FWaiter& Old : Superseded)
		{
			Old(false);
		}
		return Mine;
	}

	/** False for the answer to a refresh that was finished or superseded. */
	bool IsCurrent(uint32 InTicket) const { return bInFlight && InTicket == Ticket; }

	const FString& GetToken() const { return Token; }

	/** Close the refresh and hand back its waiters, for the caller to run once its own state is settled. */
	TArray<FWaiter> Finish()
	{
		bInFlight = false;
		Token.Reset();
		TArray<FWaiter> Out = MoveTemp(Waiters);
		Waiters.Reset();
		return Out;
	}

private:
	FString Token;
	TArray<FWaiter> Waiters;
	uint32 Ticket = 0;
	bool bInFlight = false;
};

enum class EKBVESupabaseRefreshFailure : uint8
{
	/** GoTrue refused the token: the session is over. */
	Rejected,
	/** The answer never came or says to try later: the session stands. */
	Transient,
	Other,
};

/** HttpStatus is 0 when no response arrived. */
inline EKBVESupabaseRefreshFailure KBVESupabaseRefreshFailure(int32 HttpStatus)
{
	if (HttpStatus == 400 || HttpStatus == 401)
	{
		return EKBVESupabaseRefreshFailure::Rejected;
	}
	if (HttpStatus == 0 || HttpStatus == 429 || HttpStatus >= 500)
	{
		return EKBVESupabaseRefreshFailure::Transient;
	}
	return EKBVESupabaseRefreshFailure::Other;
}
