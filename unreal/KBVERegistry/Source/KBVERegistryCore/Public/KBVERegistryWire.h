#pragma once

#include "CoreMinimal.h"
#include "KBVERegistryTypes.h"

#include <type_traits>

/**
 * Reads one protobuf message. Next() steps to each field in turn, and the field
 * is then read or skipped. Bytes that do not parse fail the reader for good, and
 * a field read after that keeps the value it had.
 */
class KBVEREGISTRYCORE_API FKBVEWireReader
{
public:
	explicit FKBVEWireReader(TConstArrayView<uint8> InBytes) : Bytes(InBytes) {}

	bool Next();
	int32 Field() const { return FieldNumber; }
	void Skip();
	bool IsOk() const { return !bFailed; }

	void Read(bool& Out);
	void Read(int32& Out);
	void Read(int64& Out);
	void Read(float& Out);
	void Read(double& Out);
	void Read(FString& Out);
	void Read(TArray<uint8>& Out);
	void Read(FDateTime& Out);
	void Read(FKBVERegistryUlid& Out);
	void Read(FKBVERegistryStruct& Out);

	/** An enum, or a message by its own KBVEDecode. */
	template <typename T>
	void Read(T& Out)
	{
		if constexpr (std::is_enum_v<T>)
		{
			int64 Number = 0;
			Read(Number);
			// A value newer than this build reads as unspecified.
			Out = static_cast<T>(Number >= 0 && Number <= 255 ? Number : 0);
		}
		else
		{
			FKBVEWireReader Inner(TakeBytes());
			KBVEDecode(Inner, Out);
			bFailed |= Inner.bFailed;
		}
	}

	template <typename T>
	void ReadAdd(TArray<T>& Out)
	{
		if constexpr (std::is_arithmetic_v<T> || std::is_enum_v<T>)
		{
			if (Wire == EWire::Bytes)
			{
				FKBVEWireReader Packed(TakeBytes());
				Packed.Wire = std::is_same_v<T, float> ? EWire::Fixed32
					: std::is_same_v<T, double> ? EWire::Fixed64
					: EWire::Varint;
				while (Packed.At < Packed.Bytes.Num() && !Packed.bFailed)
				{
					T Value{};
					Packed.Read(Value);
					if (!Packed.bFailed) Out.Add(Value);
				}
				bFailed |= Packed.bFailed;
				return;
			}
		}
		T Value{};
		Read(Value);
		if (!bFailed) Out.Add(MoveTemp(Value));
	}

	template <typename K, typename V>
	void ReadMap(TMap<K, V>& Out)
	{
		FKBVEWireReader Entry(TakeBytes());
		K Key{};
		V Value{};
		while (Entry.Next())
		{
			switch (Entry.Field())
			{
			case 1: Entry.Read(Key); break;
			case 2: Entry.Read(Value); break;
			default: Entry.Skip(); break;
			}
		}
		bFailed |= Entry.bFailed;
		if (!bFailed) Out.Add(MoveTemp(Key), MoveTemp(Value));
	}

private:
	enum class EWire : uint8
	{
		Varint = 0,
		Fixed64 = 1,
		Bytes = 2,
		Fixed32 = 5
	};

	bool Expect(EWire Want);
	uint64 TakeVarint();
	uint64 TakeFixed(int32 Size);
	TConstArrayView<uint8> TakeBytes();

	TConstArrayView<uint8> Bytes;
	int32 At = 0;
	int32 FieldNumber = 0;
	EWire Wire = EWire::Varint;
	bool bFailed = false;
};
