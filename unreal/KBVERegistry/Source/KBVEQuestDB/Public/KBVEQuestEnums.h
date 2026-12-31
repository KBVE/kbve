#pragma once

#include "CoreMinimal.h"
#include "Generated/KBVEQuestDBProtoTypes.h"
#include "KBVEQuestEnums.generated.h"

UENUM(BlueprintType)
enum class EKBVEQuestCategory : uint8
{
	Main      UMETA(DisplayName = "Main"),
	Side      UMETA(DisplayName = "Side"),
	Daily     UMETA(DisplayName = "Daily"),
	Event     UMETA(DisplayName = "Event"),
	Challenge UMETA(DisplayName = "Challenge"),
	Tutorial  UMETA(DisplayName = "Tutorial"),
	Bounty    UMETA(DisplayName = "Bounty"),
	Guild     UMETA(DisplayName = "Guild")
};

UENUM(BlueprintType)
enum class EKBVEObjectiveType : uint8
{
	Collect  UMETA(DisplayName = "Collect"),
	Kill     UMETA(DisplayName = "Kill"),
	Visit    UMETA(DisplayName = "Visit"),
	Interact UMETA(DisplayName = "Interact"),
	Escort   UMETA(DisplayName = "Escort"),
	Defend   UMETA(DisplayName = "Defend"),
	Craft    UMETA(DisplayName = "Craft"),
	Explore  UMETA(DisplayName = "Explore"),
	Custom   UMETA(DisplayName = "Custom"),
	Capture  UMETA(DisplayName = "Capture")
};

UENUM(BlueprintType)
enum class EKBVEFailurePolicy : uint8
{
	Permanent   UMETA(DisplayName = "Permanent"),
	RetryStep   UMETA(DisplayName = "Retry Step"),
	RetryQuest  UMETA(DisplayName = "Retry Quest"),
	SoftFail    UMETA(DisplayName = "Soft Fail")
};

UENUM(BlueprintType)
enum class EKBVERewardPolicy : uint8
{
	Individual UMETA(DisplayName = "Individual"),
	Shared     UMETA(DisplayName = "Shared"),
	Leader     UMETA(DisplayName = "Leader")
};

UENUM(BlueprintType)
enum class EKBVEQuestStatus : uint8
{
	Locked    UMETA(DisplayName = "Locked"),
	Available UMETA(DisplayName = "Available"),
	Active    UMETA(DisplayName = "Active"),
	Complete  UMETA(DisplayName = "Complete"),
	TurnedIn  UMETA(DisplayName = "Turned In"),
	Failed    UMETA(DisplayName = "Failed"),
	Abandoned UMETA(DisplayName = "Abandoned")
};

// A value the row leaves unspecified reads as the default case.
namespace KBVEQuestEnum
{
	FORCEINLINE EKBVEQuestCategory Category(EKBVEGenQuestCategory Value)
	{
		switch (Value)
		{
			case EKBVEGenQuestCategory::Side: return EKBVEQuestCategory::Side;
			case EKBVEGenQuestCategory::Daily: return EKBVEQuestCategory::Daily;
			case EKBVEGenQuestCategory::Event: return EKBVEQuestCategory::Event;
			case EKBVEGenQuestCategory::Challenge: return EKBVEQuestCategory::Challenge;
			case EKBVEGenQuestCategory::Tutorial: return EKBVEQuestCategory::Tutorial;
			case EKBVEGenQuestCategory::Bounty: return EKBVEQuestCategory::Bounty;
			case EKBVEGenQuestCategory::Guild: return EKBVEQuestCategory::Guild;
			default: return EKBVEQuestCategory::Main;
		}
	}

	FORCEINLINE EKBVEObjectiveType ObjectiveType(EKBVEGenQuestObjectiveType Value)
	{
		switch (Value)
		{
			case EKBVEGenQuestObjectiveType::Kill: return EKBVEObjectiveType::Kill;
			case EKBVEGenQuestObjectiveType::Visit: return EKBVEObjectiveType::Visit;
			case EKBVEGenQuestObjectiveType::Interact: return EKBVEObjectiveType::Interact;
			case EKBVEGenQuestObjectiveType::Escort: return EKBVEObjectiveType::Escort;
			case EKBVEGenQuestObjectiveType::Defend: return EKBVEObjectiveType::Defend;
			case EKBVEGenQuestObjectiveType::Craft: return EKBVEObjectiveType::Craft;
			case EKBVEGenQuestObjectiveType::Explore: return EKBVEObjectiveType::Explore;
			case EKBVEGenQuestObjectiveType::Custom: return EKBVEObjectiveType::Custom;
			case EKBVEGenQuestObjectiveType::Capture: return EKBVEObjectiveType::Capture;
			default: return EKBVEObjectiveType::Collect;
		}
	}

	FORCEINLINE EKBVEFailurePolicy FailurePolicy(EKBVEGenQuestFailurePolicy Value)
	{
		switch (Value)
		{
			case EKBVEGenQuestFailurePolicy::RetryStep: return EKBVEFailurePolicy::RetryStep;
			case EKBVEGenQuestFailurePolicy::RetryQuest: return EKBVEFailurePolicy::RetryQuest;
			case EKBVEGenQuestFailurePolicy::SoftFail: return EKBVEFailurePolicy::SoftFail;
			default: return EKBVEFailurePolicy::Permanent;
		}
	}

	FORCEINLINE EKBVERewardPolicy RewardPolicy(EKBVEGenQuestRewardPolicy Value)
	{
		switch (Value)
		{
			case EKBVEGenQuestRewardPolicy::Shared: return EKBVERewardPolicy::Shared;
			case EKBVEGenQuestRewardPolicy::Leader: return EKBVERewardPolicy::Leader;
			default: return EKBVERewardPolicy::Individual;
		}
	}
}
