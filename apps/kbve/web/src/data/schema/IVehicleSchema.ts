/**
 * Astro content schema for vehicledb rows. Enums and shapes come from the
 * proto-generated vehicledb schema; rows are the registry's dialect, so
 * proto scalars a row leaves out are optional and a fit names its mount
 * or cell flat rather than through the `at` oneof.
 */
import { z } from 'zod';
import {
	BayCellSchema,
	BaySchema,
	MediumSchema,
	MountSchema,
	StatValueSchema,
	VehicleClassSchema,
	VehicleSchema,
} from '@kbve/proto/vehicledb-schema';

export {
	MediumSchema,
	VehicleClassSchema,
	VehicleStatSchema,
	ModuleKindSchema,
	MountSizeSchema,
} from '@kbve/proto/vehicledb-schema';

export const IVehicleSchema = VehicleSchema.pick({
	id: true,
	ref: true,
	name: true,
	description: true,
	games: true,
	item: true,
	art: true,
})
	.extend({
		medium: MediumSchema,
		class: VehicleClassSchema.optional(),
		stats: z.array(StatValueSchema).optional(),
		mounts: z
			.array(
				MountSchema.partial().required({ id: true }).passthrough(),
			)
			.optional(),
		bays: z
			.array(BaySchema.partial().required({ id: true }).passthrough())
			.optional(),
		stock: z
			.array(
				z
					.object({
						item: z.string(),
						mount: z.string().optional(),
						cell: BayCellSchema.partial().optional(),
					})
					.passthrough(),
			)
			.optional(),
	})
	.passthrough();

export type IVehicle = z.infer<typeof IVehicleSchema>;
