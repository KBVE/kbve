// clang++ -std=c++20 tests/ulid_test.cpp -o ulid_test && ./ulid_test
#include "../Source/KBVEULID/Private/KBVEULIDAlgorithm.h"

#include <cstdio>
#include <cstring>
#include <set>
#include <string>

using KBVEULID::Algorithm::FGenerator;
using KBVEULID::Algorithm::SecureRandom;

static int Failures = 0;

#define CHECK(Cond) \
	do \
	{ \
		if (!(Cond)) \
		{ \
			std::printf("%s:%d: %s\n", __func__, __LINE__, #Cond); \
			++Failures; \
		} \
	} while (0)

struct FId
{
	uint8_t Bytes[16] = {};

	uint64_t Ms() const
	{
		uint64_t Out = 0;
		for (int i = 0; i < 6; ++i)
		{
			Out = Out << 8 | Bytes[i];
		}
		return Out;
	}
	bool RandomIs(const uint8_t (&Want)[10]) const { return std::memcmp(Bytes + 6, Want, 10) == 0; }
	bool operator<(const FId& Other) const { return std::memcmp(Bytes, Other.Bytes, 16) < 0; }
	bool operator==(const FId& Other) const { return std::memcmp(Bytes, Other.Bytes, 16) == 0; }
};

/** A fill that writes one byte everywhere and counts its calls. */
struct FFill
{
	uint8_t Byte = 0;
	bool bWorks = true;
	int Calls = 0;

	bool operator()(uint8_t* Out, size_t Size)
	{
		++Calls;
		if (!bWorks)
		{
			return false;
		}
		std::memset(Out, Byte, Size);
		return true;
	}
};

static void Layout()
{
	FGenerator Gen;
	FFill Fill{0xAB};
	FId Id;
	CHECK(Gen.Next(0x010203040506, Fill, Id.Bytes));
	const uint8_t Want[16] = {1, 2, 3, 4, 5, 6, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB, 0xAB};
	CHECK(std::memcmp(Id.Bytes, Want, 16) == 0);
}

static void NewMillisecondDrawsAgain()
{
	FGenerator Gen;
	FFill Fill{0x11};
	FId A, B;
	CHECK(Gen.Next(5, Fill, A.Bytes));
	Fill.Byte = 0x00;
	CHECK(Gen.Next(6, Fill, B.Bytes));
	CHECK(Fill.Calls == 2);
	CHECK(B.Ms() == 6 && B.RandomIs({}));
	CHECK(A < B);
}

static void SameMillisecondCountsUp()
{
	FGenerator Gen;
	FFill Fill{0xFF};
	// Ends in FF FF, so the second id carries across two bytes.
	auto Low = [](uint8_t* Out, size_t Size)
	{
		std::memset(Out, 0, Size);
		Out[Size - 1] = Out[Size - 2] = 0xFF;
		return true;
	};
	FId A, B, C;
	CHECK(Gen.Next(5, Low, A.Bytes));
	CHECK(Gen.Next(5, Fill, B.Bytes));
	CHECK(Gen.Next(5, Fill, C.Bytes));
	CHECK(Fill.Calls == 0);
	CHECK(B.Ms() == 5 && B.RandomIs({0, 0, 0, 0, 0, 0, 0, 1, 0, 0}));
	CHECK(C.Ms() == 5 && C.RandomIs({0, 0, 0, 0, 0, 0, 0, 1, 0, 1}));
	CHECK(A < B && B < C);
}

static void ClockBackwardsKeepsTheLastTimestamp()
{
	FGenerator Gen;
	FFill Fill{0x20};
	FId A, B, C, D;
	CHECK(Gen.Next(1000, Fill, A.Bytes));
	CHECK(Gen.Next(400, Fill, B.Bytes));
	CHECK(Gen.Next(0, Fill, C.Bytes));
	CHECK(Fill.Calls == 1);
	CHECK(B.Ms() == 1000 && C.Ms() == 1000);
	CHECK(Gen.Next(1001, Fill, D.Bytes));
	CHECK(D.Ms() == 1001 && Fill.Calls == 2);
	CHECK(A < B && B < C && C < D);
}

static void OverflowTakesTheNextMillisecond()
{
	FGenerator Gen;
	FFill Fill{0xFF};
	FId A, B, C;
	CHECK(Gen.Next(7, Fill, A.Bytes));
	Fill.Byte = 0x33;
	CHECK(Gen.Next(7, Fill, B.Bytes));
	CHECK(B.Ms() == 8);
	CHECK(B.RandomIs({0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33}));
	// The clock reaching the borrowed millisecond carries on counting.
	CHECK(Gen.Next(8, Fill, C.Bytes));
	CHECK(C.Ms() == 8 && Fill.Calls == 2);
	CHECK(A < B && B < C);
}

static void LastMillisecondOverflowFails()
{
	FGenerator Gen;
	FFill Fill{0xFF};
	FId A, B;
	CHECK(Gen.Next(UINT64_MAX, Fill, A.Bytes));
	CHECK(A.Ms() == FGenerator::MaxMs);
	CHECK(!Gen.Next(UINT64_MAX, Fill, B.Bytes));
	CHECK(B == FId{});
}

static void FailedDrawChangesNothing()
{
	FGenerator Gen;
	FFill Fill{0x44};
	FId A, B, C;
	Fill.bWorks = false;
	CHECK(!Gen.Next(5, Fill, A.Bytes));
	CHECK(A == FId{});
	Fill.bWorks = true;
	CHECK(Gen.Next(5, Fill, A.Bytes));
	CHECK(Fill.Calls == 2);
	Fill.bWorks = false;
	CHECK(!Gen.Next(9, Fill, B.Bytes));
	CHECK(B == FId{});
	CHECK(Gen.Next(5, Fill, C.Bytes));
	CHECK(C.Ms() == 5 && A < C);
}

static void SecureRandomFixesNoBit()
{
	uint8_t Seen1[10] = {}, Seen0[10] = {};
	std::set<std::string> Draws;
	for (int n = 0; n < 1000; ++n)
	{
		uint8_t Out[10] = {};
		CHECK(SecureRandom(Out, sizeof(Out)));
		for (int i = 0; i < 10; ++i)
		{
			Seen1[i] |= Out[i];
			Seen0[i] |= static_cast<uint8_t>(~Out[i]);
		}
		Draws.emplace(reinterpret_cast<const char*>(Out), sizeof(Out));
	}
	for (int i = 0; i < 10; ++i)
	{
		CHECK(Seen1[i] == 0xFF && Seen0[i] == 0xFF);
	}
	CHECK(Draws.size() == 1000);
}

static void OrderHoldsOnAWanderingClock()
{
	FGenerator Gen;
	FId Last;
	for (uint64_t n = 0; n < 100000; ++n)
	{
		FId Id;
		CHECK(Gen.Next(1000 + n / 10 - n % 7, SecureRandom, Id.Bytes));
		CHECK(Last < Id);
		Last = Id;
	}
}

int main()
{
	Layout();
	NewMillisecondDrawsAgain();
	SameMillisecondCountsUp();
	ClockBackwardsKeepsTheLastTimestamp();
	OverflowTakesTheNextMillisecond();
	LastMillisecondOverflowFails();
	FailedDrawChangesNothing();
	SecureRandomFixesNoBit();
	OrderHoldsOnAWanderingClock();
	std::printf("%d failed\n", Failures);
	return Failures != 0;
}
