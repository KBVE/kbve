// clang++ -std=c++20 tests/avatar_header_test.cpp -o avatar_header_test && ./avatar_header_test
#include "../Source/KBVEUIAuth/Private/KBVEAvatarHeader.h"

#include <cstdio>
#include <cstdlib>
#include <initializer_list>
#include <string>
#include <vector>

using FBytes = std::vector<std::uint8_t>;

static int Failures = 0;

#define CHECK(Cond) \
	do \
	{ \
		if (!(Cond)) \
		{ \
			std::printf("%s:%d: %s\n", __func__, __LINE__, #Cond); \
			++Failures; \
		} \
	} while (false)

// An exact-size heap copy, so the address sanitizer sees any read past the end.
static bool Allowed(const FBytes& Bytes)
{
	std::uint8_t* Copy = static_cast<std::uint8_t*>(std::malloc(Bytes.size() + (Bytes.empty() ? 1 : 0)));
	if (!Bytes.empty()) std::memcpy(Copy, Bytes.data(), Bytes.size());
	const bool bAllowed = KBVEUI::Avatar::IsAllowed(Copy, Bytes.size());
	std::free(Copy);
	return bAllowed;
}

static void Big(FBytes& Out, std::uint32_t Value, int Bytes)
{
	for (int Shift = (Bytes - 1) * 8; Shift >= 0; Shift -= 8) Out.push_back(static_cast<std::uint8_t>(Value >> Shift));
}

static FBytes Chunk(const std::string& Type, const FBytes& Body)
{
	FBytes Out;
	Big(Out, static_cast<std::uint32_t>(Body.size()), 4);
	Out.insert(Out.end(), Type.begin(), Type.end());
	Out.insert(Out.end(), Body.begin(), Body.end());
	Big(Out, 0, 4);
	return Out;
}

static FBytes Join(std::initializer_list<FBytes> Parts)
{
	FBytes Out;
	for (const FBytes& Part : Parts) Out.insert(Out.end(), Part.begin(), Part.end());
	return Out;
}

static const FBytes Signature = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1A, '\n'};

static FBytes Header(std::uint32_t Width, std::uint32_t Height, std::uint8_t Depth, std::uint8_t Color)
{
	FBytes Body;
	Big(Body, Width, 4);
	Big(Body, Height, 4);
	Body.insert(Body.end(), {Depth, Color, 0, 0, 0});
	return Chunk("IHDR", Body);
}

static FBytes Png(std::uint32_t Width, std::uint32_t Height, std::uint8_t Depth = 8, std::uint8_t Color = 6, const FBytes& Before = {}, const FBytes& After = {})
{
	return Join({Signature, Header(Width, Height, Depth, Color), Before, Chunk("IDAT", {1, 2, 3}), After, Chunk("IEND", {})});
}

static FBytes Segment(std::uint8_t Marker, const FBytes& Body)
{
	FBytes Out = {0xFF, Marker};
	Big(Out, static_cast<std::uint32_t>(Body.size() + 2), 2);
	return Join({Out, Body});
}

static FBytes Frame(std::uint32_t Width, std::uint32_t Height, std::uint8_t Marker = 0xC0, std::uint8_t Depth = 8, std::uint8_t Components = 3)
{
	FBytes Body = {Depth};
	Big(Body, Height, 2);
	Big(Body, Width, 2);
	Body.push_back(Components);
	for (std::uint8_t Id = 1; Id <= Components; ++Id) Body.insert(Body.end(), {Id, 0x11, 0});
	return Segment(Marker, Body);
}

static const FBytes Start = {0xFF, 0xD8};
static const FBytes App0 = Segment(0xE0, {'J', 'F', 'I', 'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0});

static void PngSizes()
{
	CHECK(Allowed(Png(1, 1)));
	CHECK(Allowed(Png(1024, 1024)));
	CHECK(Allowed(Png(1024, 1024, 1, 3)));
	CHECK(!Allowed(Png(1025, 1)));
	CHECK(!Allowed(Png(1, 1025)));
	CHECK(!Allowed(Png(0, 1)));
	CHECK(!Allowed(Png(1, 0)));
	CHECK(!Allowed(Png(0xFFFFFFFF, 0xFFFFFFFF)));
	CHECK(!Allowed(Png(0x80000001, 1)));
	for (std::uint8_t Depth : {1, 2, 4})
	{
		CHECK(!Allowed(Png(30000, 30000, Depth, 3)));
		CHECK(!Allowed(Png(30000, 30000, Depth, 0)));
	}
}

static void PngChunks()
{
	const FBytes Body = Chunk("IDAT", {1}), End = Chunk("IEND", {});
	CHECK(!Allowed(Join({Signature, Body, Header(8, 8, 8, 6), End})));
	CHECK(!Allowed(Join({Signature, Header(8, 8, 8, 6), Header(30000, 30000, 1, 3), Body, End})));
	CHECK(!Allowed(Join({Signature, Header(8, 8, 8, 6), Body})));

	FBytes ShortHeader = Png(8, 8);
	ShortHeader[11] = 12;
	CHECK(!Allowed(ShortHeader));

	FBytes HugeChunk = Png(8, 8);
	for (int Index = 33; Index < 37; ++Index) HugeChunk[Index] = 0xFF;
	CHECK(!Allowed(HugeChunk));
}

static void PngText()
{
	const FBytes Plain = Chunk("iTXt", {'k', 0, 0, 0, 0, 0, 'x'});
	const FBytes Old = Chunk("zTXt", {'k', 0, 0, 'x'});
	CHECK(Allowed(Png(8, 8, 8, 6, Join({Plain, Plain, Plain}), Join({Plain, Plain, Plain}))));
	for (const FBytes& Packed : {Old, Chunk("iTXt", {'k', 0, 1, 0, 0, 0, 'x'}), Chunk("iTXt", {}), Chunk("iTXt", {'k'}), Chunk("iTXt", {'k', 0})})
	{
		CHECK(Allowed(Png(8, 8, 8, 6, Join({Packed, Packed}), Join({Packed, Packed}))));
		CHECK(!Allowed(Png(8, 8, 8, 6, Join({Packed, Packed, Packed, Packed, Old}))));
		CHECK(!Allowed(Png(8, 8, 8, 6, Join({Packed, Packed}), Join({Packed, Packed, Old}))));
	}
}

static void JpegSizes()
{
	CHECK(Allowed(Join({Start, App0, Frame(1024, 1024)})));
	CHECK(Allowed(Join({Start, App0, Frame(1, 1, 0xC2, 8, 1)})));
	CHECK(Allowed(Join({Start, App0, {0xFF, 0xFF}, Frame(8, 8)})));
	CHECK(!Allowed(Join({Start, App0, Frame(1025, 1)})));
	CHECK(!Allowed(Join({Start, App0, Frame(1, 1025)})));
	CHECK(!Allowed(Join({Start, App0, Frame(65535, 65535)})));
	CHECK(!Allowed(Join({Start, App0, Frame(0, 8)})));
	CHECK(!Allowed(Join({Start, App0, Frame(8, 0)})));
}

static void JpegMarkers()
{
	// The thumbnail inside an Exif segment has its own frame, which is not the image's.
	const FBytes Thumbnail = Segment(0xE1, Join({Start, Frame(8, 8)}));
	CHECK(!Allowed(Join({Start, Thumbnail, Frame(4000, 4000)})));
	CHECK(Allowed(Join({Start, Segment(0xE1, Join({Start, Frame(4000, 4000)})), Frame(8, 8)})));

	CHECK(!Allowed(Join({Start, App0, Frame(8, 8, 0xC0, 12)})));
	CHECK(!Allowed(Join({Start, App0, Frame(8, 8, 0xC0, 8, 4)})));
	for (std::uint8_t Marker : {0xC3, 0xC5, 0xC9, 0xCF, 0xD8, 0xD9, 0xDA, 0x01, 0x00})
	{
		CHECK(!Allowed(Join({Start, App0, Frame(8, 8, Marker), Frame(8, 8)})));
	}
	CHECK(!Allowed(Join({Start, App0, {0x00}, Frame(8, 8)})));
	CHECK(!Allowed(Join({Start, {0xFF, 0xE0, 0, 1}, Frame(8, 8)})));
	CHECK(!Allowed(Join({Start, {0xFF, 0xE0, 0xFF, 0xFF}, Frame(8, 8)})));
	CHECK(!Allowed(Join({Start, App0})));
}

static void Truncation()
{
	const FBytes Whole[] = {Png(8, 8, 8, 6, Chunk("iTXt", {'k', 0, 0, 0, 0, 0})), Join({Start, App0, Frame(8, 8)})};
	for (const FBytes& Bytes : Whole)
	{
		CHECK(Allowed(Bytes));
		for (std::size_t Size = 0; Size < Bytes.size(); ++Size) CHECK(!Allowed(FBytes(Bytes.begin(), Bytes.begin() + static_cast<std::ptrdiff_t>(Size))));
	}
}

static void OtherFormats()
{
	CHECK(!KBVEUI::Avatar::IsAllowed(nullptr, 0));
	for (const std::string& Magic : {std::string("BM"), std::string("\0\0\1\0", 4), std::string("II*\0", 4), std::string("MM\0*", 4), std::string("DDS "), std::string("#?RADIANCE"), std::string("icns"), std::string("GIF89a"), std::string("RIFF")})
	{
		FBytes Bytes(Magic.begin(), Magic.end());
		Bytes.resize(256);
		CHECK(!Allowed(Bytes));
	}
}

static void FileSize()
{
	const std::size_t Rest = Png(8, 8, 8, 6, Chunk("tEXt", {})).size();
	const FBytes Fits = Png(8, 8, 8, 6, Chunk("tEXt", FBytes(KBVEUI::Avatar::MaxBytes - Rest)));
	const FBytes Over = Png(8, 8, 8, 6, Chunk("tEXt", FBytes(KBVEUI::Avatar::MaxBytes - Rest + 1)));
	CHECK(Allowed(Fits));
	CHECK(!Allowed(Over));
}

int main()
{
	PngSizes();
	PngChunks();
	PngText();
	JpegSizes();
	JpegMarkers();
	Truncation();
	OtherFormats();
	FileSize();
	if (Failures == 0) std::printf("ok\n");
	return Failures == 0 ? 0 : 1;
}
