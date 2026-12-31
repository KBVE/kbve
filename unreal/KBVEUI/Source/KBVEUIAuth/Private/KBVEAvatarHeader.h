#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

/** Decides from an avatar's undecoded bytes whether it is safe to decode. Engine-free, so tests/ can build it alone. */
namespace KBVEUI::Avatar
{
	inline constexpr std::size_t MaxBytes = 2 * 1024 * 1024;
	inline constexpr std::uint32_t MaxPixels = 1024;

	/** libpng inflates each packed text chunk to as much as 8 MB. Photo editors write one or two. */
	inline constexpr int MaxPackedTexts = 4;

	inline std::uint32_t ReadBig16(const std::uint8_t* P)
	{
		return (std::uint32_t(P[0]) << 8) | P[1];
	}

	inline std::uint32_t ReadBig32(const std::uint8_t* P)
	{
		return (ReadBig16(P) << 16) | ReadBig16(P + 2);
	}

	inline bool IsSideAllowed(std::uint32_t Side)
	{
		return Side > 0 && Side <= MaxPixels;
	}

	/** True unless the iTXt body is stored plain: keyword, NUL, compression flag 0. */
	inline bool IsTextPacked(const std::uint8_t* Body, std::size_t Length)
	{
		const void* Nul = Length > 0 ? std::memchr(Body, 0, Length) : nullptr;
		if (!Nul) return true;
		const std::size_t Flag = static_cast<std::size_t>(static_cast<const std::uint8_t*>(Nul) - Body) + 1;
		return Flag >= Length || Body[Flag] != 0;
	}

	/** Walks every chunk, since libpng also reads the text that follows the pixels. */
	inline bool IsPngAllowed(const std::uint8_t* Data, std::size_t Size)
	{
		constexpr std::size_t Signature = 8, ChunkHead = 8, ChunkCrc = 4;
		std::size_t Pos = Signature;
		int PackedTexts = 0;
		while (Size - Pos >= ChunkHead + ChunkCrc)
		{
			const std::uint32_t Length = ReadBig32(Data + Pos);
			const std::uint8_t* Type = Data + Pos + 4;
			const std::uint8_t* Body = Data + Pos + ChunkHead;
			if (Length > Size - Pos - ChunkHead - ChunkCrc) return false;

			const bool bHeader = std::memcmp(Type, "IHDR", 4) == 0;
			if (bHeader != (Pos == Signature)) return false;
			if (bHeader && (Length != 13 || !IsSideAllowed(ReadBig32(Body)) || !IsSideAllowed(ReadBig32(Body + 4)))) return false;
			const bool bPacked = std::memcmp(Type, "zTXt", 4) == 0 || (std::memcmp(Type, "iTXt", 4) == 0 && IsTextPacked(Body, Length));
			if (bPacked && ++PackedTexts > MaxPackedTexts) return false;
			if (std::memcmp(Type, "IEND", 4) == 0) return true;

			Pos += ChunkHead + Length + ChunkCrc;
		}
		return false;
	}

	/** Reads the first frame header. Only baseline, extended and progressive Huffman frames of 8 bits are taken. */
	inline bool IsJpegAllowed(const std::uint8_t* Data, std::size_t Size)
	{
		std::size_t Pos = 2;
		while (Size - Pos >= 4)
		{
			if (Data[Pos] != 0xFF) return false;
			const std::uint8_t Marker = Data[Pos + 1];
			if (Marker == 0xFF)
			{
				++Pos;
				continue;
			}

			const std::uint8_t* Segment = Data + Pos + 2;
			const std::uint32_t Length = ReadBig16(Segment);
			if (Length < 2 || Length > Size - Pos - 2) return false;

			if (Marker >= 0xC0 && Marker <= 0xC2)
			{
				return Length >= 8
					&& Segment[2] == 8
					&& IsSideAllowed(ReadBig16(Segment + 3))
					&& IsSideAllowed(ReadBig16(Segment + 5))
					&& (Segment[7] == 1 || Segment[7] == 3)
					&& Length == 8u + 3u * Segment[7];
			}

			const bool bTables = Marker == 0xC4 || Marker == 0xDB || Marker == 0xDD;
			const bool bMetadata = (Marker >= 0xE0 && Marker <= 0xEF) || Marker == 0xFE;
			if (!bTables && !bMetadata) return false;
			Pos += 2 + Length;
		}
		return false;
	}

	/** PNG and JPEG only: the engine would also take formats whose size cannot be read this cheaply. */
	inline bool IsAllowed(const std::uint8_t* Data, std::size_t Size)
	{
		constexpr std::uint8_t Png[]  = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1A, '\n'};
		constexpr std::uint8_t Jpeg[] = {0xFF, 0xD8, 0xFF};
		if (!Data || Size > MaxBytes) return false;
		if (Size >= sizeof(Png) && std::memcmp(Data, Png, sizeof(Png)) == 0) return IsPngAllowed(Data, Size);
		if (Size >= sizeof(Jpeg) && std::memcmp(Data, Jpeg, sizeof(Jpeg)) == 0) return IsJpegAllowed(Data, Size);
		return false;
	}
}
