#pragma once

#include "CoreMinimal.h"

namespace KBVEPost
{
	/** Where the view sits in a scene texture; the renderer binds a 1x1 dummy when nothing drew custom depth. */
	inline FIntRect ViewRectIn(const FIntRect& ViewRect, const FIntPoint& Extent)
	{
		const bool bFits = ViewRect.Area() > 0 && ViewRect.Min.X >= 0 && ViewRect.Min.Y >= 0
			&& ViewRect.Max.X <= Extent.X && ViewRect.Max.Y <= Extent.Y;
		return bFits ? ViewRect : FIntRect(FIntPoint::ZeroValue, Extent);
	}
}
