shader_type spatial;
render_mode unshaded, cull_front, shadows_disabled, depth_draw_never, depth_test_disabled, fog_disabled;
stencil_mode read, compare_not_equal, 1;

// Drawn over all the room a shadow may take up, and falls on whatever is seen there.
uniform sampler2D seen : hint_depth_texture, filter_nearest, repeat_disable;
// The way the light goes, and pixels of the picture to a metre of height and of width.
uniform vec3 sun;
uniform vec2 metre;

// The shape of whoever casts it, from the same layer as their picture.
uniform sampler2DArray layers : filter_nearest, repeat_disable;
uniform vec2 cell;
uniform vec2 foot;
uniform vec3 color : source_color = vec3(0.02, 0.03, 0.06);
uniform float dark = 0.72;
instance uniform int layer = 0;
instance uniform float much = 1.0;
// The ground under the left foot in the picture, and then under the right, from `foot`.
instance uniform vec4 soles = vec4(0.0);
// How far along the light and across it a pixel to the right in the picture is, and then one down.
uniform vec4 ground;
// How high in the picture the legs part. From there up a body has one shadow.
const float FORK = 50.0;

float what(vec2 at) {
	if (any(lessThan(at, vec2(0.0))) || any(greaterThanEqual(at, cell))) {
		return 0.0;
	}
	return texelFetch(layers, ivec3(ivec2(at), layer), 0).r * 255.0;
}

// A body is as its picture, stood up. Its feet are not both right below it, so each leg stands on
// its own and comes to the rest where they part.
float there(vec2 along, vec2 sole, bool right) {
	vec2 off = ground.xy * sole.x + ground.zw * sole.y;
	// Higher for a foot far out toward the light, or its leg would be folded up.
	float fork = max(FORK, off.x / 0.7);
	float high = along.x < fork ? (along.x - off.x) / (1.0 - off.x / fork) : along.x;
	float low = max(1.0 - high / fork, 0.0);
	float wide = along.y - off.y * low;
	// Toes lie along the ground, and would hang down from it if they were stood up with the rest.
	if (high < 8.0 && abs(wide) > 5.0) {
		return 0.0;
	}
	vec2 at = foot + vec2(wide, -high) + sole * low;
	float it = what(at);
	// What is below the ground is the sole. Air before a body may be before either leg.
	if (high < 0.0 || it > 127.5 != right && it < 220.5) {
		return 0.0;
	}
	// The air behind a blade, which is the last three colors of gear, lets the light by.
	return it < 0.5 || (it > 92.5 && it < 95.5) ? 0.0 : 1.0;
}

varying flat vec3 stand;

void vertex() {
	stand = NODE_POSITION_WORLD;
}

void fragment() {
	float depth = texture(seen, SCREEN_UV).r;
#if CURRENT_RENDERER == RENDERER_COMPATIBILITY
	depth = depth * 2.0 - 1.0;
#endif
	vec4 view = INV_PROJECTION_MATRIX * vec4(SCREEN_UV * 2.0 - 1.0, depth, 1.0);
	vec3 at = (INV_VIEW_MATRIX * vec4(view.xyz / view.w, 1.0)).xyz;
	vec3 facing = cross(dFdy(at), dFdx(at));
	facing *= sign(dot(facing, INV_VIEW_MATRIX[2].xyz));
	vec2 off = at.xz - stand.xz;
	vec2 away = sun.xz / -sun.y;
	// The light does not come to what is turned from it, and who stands beyond a thing does not shade it.
	if (dot(facing, sun) >= 0.0 || (at.y > 0.2 && dot(off, away) < 0.0)) {
		discard;
	}
	// Where the light would go on to if it came down to the ground.
	off += away * at.y;
	// How far along the light from the middle of them this is, as the height it is the shadow of,
	// and how far across it.
	vec2 along = vec2(dot(off, away) / dot(away, away), dot(off, normalize(vec2(-away.y, away.x)))) * metre;
	if (along.x > foot.y + 4.0 || along.x < foot.y - cell.y - 4.0 || abs(along.y) > cell.x) {
		discard;
	}
	// Sharp at the feet, and softer and fainter the further off what casts it is.
	float high = clamp(along.x / foot.y, 0.0, 1.0);
	float soft = mix(0.4, 4.0, high);
	float sum = 0.0;
	for (int y = -2; y <= 2; y++) {
		for (int x = -2; x <= 2; x++) {
			vec2 by = along + vec2(float(y), float(x)) * soft * 0.5;
			sum += max(there(by, soles.xy, false), there(by, soles.zw, true));
		}
	}
	ALBEDO = color;
	ALPHA = sum / 25.0 * dark * mix(1.0, 0.6, high) * much * smoothstep(-0.3, 0.0, stand.y);
}
