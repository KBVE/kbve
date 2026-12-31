#pragma once

// Engine-free, so tests/ulid_test.cpp can build it with a plain compiler.

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32)
// Declared rather than included: bcrypt.h needs windows.h, whose macros clash with the engine's.
extern "C" long __stdcall BCryptGenRandom(void* Algorithm, unsigned char* Buffer, unsigned long Size, unsigned long Flags);
#elif defined(__APPLE__)
#include <stdlib.h>
#elif defined(__linux__)
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
#else
#error "KBVEULID has no CSPRNG for this platform"
#endif

namespace KBVEULID::Algorithm
{
	/** Fills Out from the platform CSPRNG; false means Out must not be used. */
	inline bool SecureRandom(uint8_t* Out, size_t Size)
	{
#if defined(_WIN32)
		constexpr unsigned long UseSystemPreferredRng = 2;
		return BCryptGenRandom(nullptr, Out, static_cast<unsigned long>(Size), UseSystemPreferredRng) == 0;
#elif defined(__APPLE__)
		arc4random_buf(Out, Size);
		return true;
#else
		const int File = open("/dev/urandom", O_RDONLY | O_CLOEXEC);
		if (File < 0)
		{
			return false;
		}
		size_t Filled = 0;
		while (Filled < Size)
		{
			const ssize_t Got = read(File, Out + Filled, Size - Filled);
			if (Got > 0)
			{
				Filled += static_cast<size_t>(Got);
			}
			else if (Got == 0 || errno != EINTR)
			{
				break;
			}
		}
		close(File);
		return Filled == Size;
#endif
	}

	/** Every ULID sorts after the one before it. Not thread-safe. */
	class FGenerator
	{
	public:
		static constexpr uint64_t MaxMs = (uint64_t{1} << 48) - 1;

		/** Fill is bool(uint8_t*, size_t). False leaves Out and the generator as they were. */
		template <typename FillType>
		bool Next(uint64_t NowMs, FillType&& Fill, uint8_t (&Out)[16])
		{
			uint64_t Ms = NowMs < MaxMs ? NowMs : MaxMs;
			uint8_t Random[RandomSize];

			// A clock that stands still or runs backwards keeps the last timestamp.
			bool bFresh = !bStarted || Ms > LastMs;
			if (!bFresh)
			{
				Ms = LastMs;
				if (!Increment(Random))
				{
					if (LastMs == MaxMs)
					{
						return false;
					}
					// The spec fails here; New() cannot, so it borrows the next millisecond.
					Ms = LastMs + 1;
					bFresh = true;
				}
			}
			if (bFresh && !Fill(Random, RandomSize))
			{
				return false;
			}

			bStarted = true;
			LastMs = Ms;
			for (int i = 0; i < 6; ++i)
			{
				Out[i] = static_cast<uint8_t>(Ms >> (40 - 8 * i));
			}
			for (size_t i = 0; i < RandomSize; ++i)
			{
				Out[6 + i] = LastRandom[i] = Random[i];
			}
			return true;
		}

	private:
		static constexpr size_t RandomSize = 10;

		/** Writes LastRandom + 1; false when it overflows 80 bits. */
		bool Increment(uint8_t (&Random)[RandomSize]) const
		{
			unsigned Carry = 1;
			for (size_t i = RandomSize; i-- > 0;)
			{
				const unsigned Sum = LastRandom[i] + Carry;
				Random[i] = static_cast<uint8_t>(Sum);
				Carry = Sum >> 8;
			}
			return Carry == 0;
		}

		bool bStarted = false;
		uint64_t LastMs = 0;
		uint8_t LastRandom[RandomSize] = {};
	};
}
