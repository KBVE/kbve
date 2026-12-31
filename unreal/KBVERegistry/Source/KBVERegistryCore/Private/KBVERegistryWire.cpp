#include "KBVERegistryWire.h"

bool FKBVEWireReader::Next()
{
	if (bFailed || At >= Bytes.Num())
	{
		return false;
	}
	const uint64 Tag = TakeVarint();
	const uint64 Number = Tag >> 3;
	const uint8 Kind = static_cast<uint8>(Tag & 7);
	// 3 and 4 are proto2 groups, which nothing here writes.
	if (Number == 0 || Number > 536870911 || (Kind > 2 && Kind != 5))
	{
		bFailed = true;
	}
	if (bFailed)
	{
		return false;
	}
	FieldNumber = static_cast<int32>(Number);
	Wire = static_cast<EWire>(Kind);
	return true;
}

void FKBVEWireReader::Skip()
{
	switch (Wire)
	{
	case EWire::Varint: TakeVarint(); break;
	case EWire::Fixed64: TakeFixed(8); break;
	case EWire::Fixed32: TakeFixed(4); break;
	case EWire::Bytes: TakeBytes(); break;
	}
}

bool FKBVEWireReader::Expect(EWire Want)
{
	bFailed |= Wire != Want;
	return !bFailed;
}

uint64 FKBVEWireReader::TakeVarint()
{
	uint64 Value = 0;
	for (int32 Shift = 0; Shift < 64 && !bFailed && At < Bytes.Num(); Shift += 7)
	{
		const uint8 Byte = Bytes[At++];
		Value |= static_cast<uint64>(Byte & 0x7F) << Shift;
		if (Byte < 0x80)
		{
			return Value;
		}
	}
	bFailed = true;
	return 0;
}

uint64 FKBVEWireReader::TakeFixed(int32 Size)
{
	if (bFailed || Bytes.Num() - At < Size)
	{
		bFailed = true;
		return 0;
	}
	uint64 Value = 0;
	for (int32 Byte = 0; Byte < Size; ++Byte)
	{
		Value |= static_cast<uint64>(Bytes[At++]) << (8 * Byte);
	}
	return Value;
}

TConstArrayView<uint8> FKBVEWireReader::TakeBytes()
{
	if (!Expect(EWire::Bytes))
	{
		return {};
	}
	const uint64 Size = TakeVarint();
	if (bFailed || Size > static_cast<uint64>(Bytes.Num() - At))
	{
		bFailed = true;
		return {};
	}
	const TConstArrayView<uint8> Taken = Bytes.Slice(At, static_cast<int32>(Size));
	At += static_cast<int32>(Size);
	return Taken;
}

void FKBVEWireReader::Read(int64& Out)
{
	if (!Expect(EWire::Varint)) return;
	const uint64 Value = TakeVarint();
	if (!bFailed) Out = static_cast<int64>(Value);
}

void FKBVEWireReader::Read(int32& Out)
{
	int64 Value = Out;
	Read(Value);
	Out = static_cast<int32>(Value);
}

void FKBVEWireReader::Read(bool& Out)
{
	int64 Value = Out ? 1 : 0;
	Read(Value);
	Out = Value != 0;
}

void FKBVEWireReader::Read(float& Out)
{
	if (!Expect(EWire::Fixed32)) return;
	const uint32 Bits = static_cast<uint32>(TakeFixed(4));
	if (!bFailed) FMemory::Memcpy(&Out, &Bits, sizeof(Out));
}

void FKBVEWireReader::Read(double& Out)
{
	if (!Expect(EWire::Fixed64)) return;
	const uint64 Bits = TakeFixed(8);
	if (!bFailed) FMemory::Memcpy(&Out, &Bits, sizeof(Out));
}

void FKBVEWireReader::Read(FString& Out)
{
	const TConstArrayView<uint8> Text = TakeBytes();
	if (!bFailed) Out = FString::ConstructFromPtrSize(reinterpret_cast<const UTF8CHAR*>(Text.GetData()), Text.Num());
}

void FKBVEWireReader::Read(TArray<uint8>& Out)
{
	const TConstArrayView<uint8> Raw = TakeBytes();
	if (!bFailed)
	{
		Out.Reset(Raw.Num());
		Out.Append(Raw.GetData(), Raw.Num());
	}
}

void FKBVEWireReader::Read(FDateTime& Out)
{
	FKBVEWireReader Inner(TakeBytes());
	int64 Seconds = 0;
	int32 Nanos = 0;
	while (Inner.Next())
	{
		switch (Inner.Field())
		{
		case 1: Inner.Read(Seconds); break;
		case 2: Inner.Read(Nanos); break;
		default: Inner.Skip(); break;
		}
	}
	bFailed |= Inner.bFailed;
	// A tick is 100 nanoseconds.
	if (!bFailed) Out = FDateTime::FromUnixTimestamp(Seconds) + FTimespan(static_cast<int64>(Nanos / 100));
}

void FKBVEWireReader::Read(FKBVERegistryUlid& Out)
{
	FKBVEWireReader Inner(TakeBytes());
	while (Inner.Next())
	{
		if (Inner.Field() == 1) Inner.Read(Out.Value);
		else Inner.Skip();
	}
	bFailed |= Inner.bFailed;
}

void FKBVEWireReader::Read(FKBVERegistryStruct& Out)
{
	FKBVEWireReader Fields(TakeBytes());
	while (Fields.Next())
	{
		if (Fields.Field() != 1)
		{
			Fields.Skip();
			continue;
		}
		FKBVEWireReader Entry(Fields.TakeBytes());
		FString Key;
		TConstArrayView<uint8> Raw;
		while (Entry.Next())
		{
			switch (Entry.Field())
			{
			case 1: Entry.Read(Key); break;
			case 2: Raw = Entry.TakeBytes(); break;
			default: Entry.Skip(); break;
			}
		}
		bool bRead = false;
		FKBVEWireReader Value(Raw);
		while (Value.Next())
		{
			switch (Value.Field())
			{
			case 2: Value.Read(Out.Numbers.FindOrAdd(Key)); bRead = true; break;
			case 3: Value.Read(Out.Strings.FindOrAdd(Key)); bRead = true; break;
			case 4: Value.Read(Out.Flags.FindOrAdd(Key)); bRead = true; break;
			default: Value.Skip(); break;
			}
		}
		if (!bRead) Out.Unread.Add(Key);
		bFailed |= Entry.bFailed || Value.bFailed;
	}
	bFailed |= Fields.bFailed;
}
