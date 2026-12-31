#include "SimgridWorldBridge.h"
#include "KBVEWorldHeightfield.h"
#include "SimgridCoords.h"

void USimgridWorldBridge::Init(int64 InSeed)
{
	Seed = InSeed;
}

float USimgridWorldBridge::SampleHeight(float Wx, float Wy) const
{
	if (HeightSampler)
	{
		return HeightSampler(Wx, Wy);
	}
	return FKBVEWorldHeightfield::HeightAt(
		FKBVEWorldHeightfield::SeedFromWorld(Seed),
		Wx / FSimgridCoords::TILE_SIZE,
		Wy / FSimgridCoords::TILE_SIZE);
}
