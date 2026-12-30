export type AmbientMode = 'off' | 'rain' | 'ocean' | 'clouds';

/** Clip-space quad: the effect covers whatever box it is put in. */
const VERT = /* glsl */ `
  attribute vec2 position;
  varying vec2 vUv;
  void main() { vUv = position * 0.5 + 0.5; gl_Position = vec4(position, 0.0, 1.0); }
`;

// Rain: three layered falling streak fields with a slight wind tilt.
const RAIN = /* glsl */ `
  uniform float uTime;
  uniform vec3  uColor;
  uniform float uIntensity;
  varying vec2  vUv;

  float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.545); }

  void main() {
    vec3  col   = mix(vec3(0.5, 0.75, 1.0), uColor, 0.2);
    float total = 0.0;

    for (int i = 0; i < 3; i++) {
      float fi    = float(i);
      float cols  = 35.0 + fi * 22.0;
      float speed = 1.1  + fi * 0.55;
      float len   = 0.09 - fi * 0.02;
      float dim   = 0.75 - fi * 0.18;

      // Slight wind tilt
      vec2 uv2 = vec2(vUv.x + vUv.y * 0.07, vUv.y);

      float cx    = floor(uv2.x * cols);
      float phase = hash(vec2(cx, fi * 3.7 + 1.0));
      float t     = fract(uTime * speed + phase);

      float dx    = fract(uv2.x * cols) - 0.5;
      float dy    = uv2.y - t;

      // Streak: tail fading behind the drop tip
      float streak = smoothstep(-len, 0.0, dy) * smoothstep(0.006, 0.0, dy);
      // Narrow horizontal profile
      float xMask  = smoothstep(0.18, 0.0, abs(dx));

      total += streak * xMask * dim;
    }

    gl_FragColor = vec4(col, clamp(total, 0.0, 1.0) * uIntensity * 0.72);
  }
`;

// Ocean: layered sine waves with foam crests and sparkle.
const OCEAN = /* glsl */ `
  uniform float uTime;
  uniform vec3  uColor;
  uniform float uIntensity;
  varying vec2  vUv;

  float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.545); }

  void main() {
    vec3  oceanCol = mix(vec3(0.0, 0.22, 0.5),  uColor, 0.15);
    vec3  foamCol  = mix(vec3(0.75, 0.9, 1.0), uColor, 0.1);
    float total    = 0.0;
    vec3  color    = vec3(0.0);

    for (int i = 0; i < 5; i++) {
      float fi    = float(i);
      float freq  = 2.0 + fi * 1.2;
      float speed = 0.18 + fi * 0.05;
      float amp   = 0.038 - fi * 0.005;
      float baseY = 0.18 + fi * 0.16;

      float wave  = amp * sin(vUv.x * freq * 6.2832 + uTime * speed)
                  + amp * 0.4 * sin(vUv.x * freq * 1.7 * 6.2832 - uTime * speed * 0.8 + fi);

      float waveY = baseY + wave;
      float dist  = vUv.y - waveY;

      // Foam crest
      float foam = smoothstep(0.013, 0.0, abs(dist)) * 1.3;
      // Water fill below crest
      float fill = smoothstep(0.0, -0.11, dist) * 0.28;
      float lum  = 0.85 - fi * 0.12;

      total += (foam + fill) * lum;
      color += (foamCol * foam + oceanCol * fill) * lum;
    }

    // Random foam sparkles
    float sp = step(0.964, hash(floor(vUv * vec2(80.0, 50.0)) + vec2(floor(uTime * 6.0), 0.0)));
    color  += vec3(0.88, 0.95, 1.0) * sp;
    total  += sp * 0.5;

    vec3 finalCol = total > 0.001 ? color / total : oceanCol;
    gl_FragColor  = vec4(finalCol, clamp(total, 0.0, 1.0) * uIntensity * 0.58);
  }
`;

// Clouds, adapted from mrdoob's example.
const CLOUDS = /* glsl */ `
  precision highp float;
  uniform vec2  iResolution;
  uniform float iTime;
  uniform float uIntensity;

  vec3 hsv2rgb(float h, float s, float v) {
    vec4 K = vec4(1.0, 2.0/3.0, 1.0/3.0, 3.0);
    vec3 p = abs(fract(vec3(h) + K.xyz) * 6.0 - K.www);
    return v * mix(K.xxx, clamp(p - K.xxx, 0.0, 1.0), s);
  }

  void main() {
    vec2 FC = gl_FragCoord.xy;
    vec2 r  = iResolution.xy;

    vec3 d = vec3((FC.x - 0.5*r.x) / r.x,
                  (FC.y - 0.5*r.y) / r.y,
                  0.57);
    d.y -= 0.28;
    d.x -= 0.12;

    float a  = sin(iTime * 0.055) * 0.5;
    float ca = cos(a), sa = sin(a);
    d.xz = mat2(ca, -sa, sa, ca) * d.xz;

    float e = 0.0, g = 0.0, R = 0.0, s = 0.0;
    vec3 q = vec3(0.0, -1.0, -1.0);
    vec3 p;
    vec4 o = vec4(0.0);

    for (float i = 1.0; i <= 79.0; i++) {
      o.rgb -= hsv2rgb(0.58, R + g * 0.18, e - e * i / 4.5);
      s = 2.8;
      q += d * e * R * 0.6;
      p  = q;
      g += p.y / s;

      float oldPx = p.x;
      R = length(p);
      float newPy = exp2(mod(-0.25 - p.z, s) / R);
      p = vec3(R, newPy, oldPx);
      p.y -= 1.0;
      e    = p.y;

      float tOff = iTime * 0.08;
      for (s = 2.8; s < 1000.0; s += s) {
        e -= abs(dot(sin(p.xzy * s + e * p.y + tOff),
                     cos(p.zzz * s - e       + tOff)) / s * 0.32);
      }
    }

    vec3 col = clamp(-o.rgb, 0.0, 1.0);
    col = pow(col, vec3(0.4545));
    float lum = dot(col, vec3(0.299, 0.587, 0.114));

    float c = clamp((lum - 0.02) / 0.75, 0.0, 1.0);
    c = pow(c, 0.5);

    vec3 shadow    = vec3(0.62, 0.70, 0.78);
    vec3 highlight = vec3(0.99, 0.97, 0.91);
    vec3 cloudCol  = mix(shadow, highlight, c);
    vec3 sky       = vec3(0.53, 0.78, 0.90);
    float mask     = clamp(c * 4.0, 0.0, 1.0);
    vec3 finalCol  = mix(sky, cloudCol, mask);

    // Use cloud density as alpha so video shows through thin areas
    gl_FragColor = vec4(finalCol, clamp(lum * 1.4, 0.0, 1.0) * uIntensity * 0.72);
  }
`;

const FRAG: Record<Exclude<AmbientMode, 'off'>, string> = {
	rain: RAIN,
	ocean: OCEAN,
	clouds: CLOUDS,
};

const FALLBACK: [number, number, number] = [0.65, 0.55, 0.98];

/** Any CSS colour as 0..1 RGB, read back through a 2D context. */
function rgb(css: string): [number, number, number] {
	const c = document.createElement('canvas').getContext('2d');
	if (!c) return FALLBACK;
	c.fillStyle = css;
	const m = /^#([0-9a-f]{6})$/i.exec(String(c.fillStyle));
	if (!m) return FALLBACK;
	const n = parseInt(m[1], 16);
	return [(n >> 16) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

function picture(
	host: HTMLElement,
	mode: Exclude<AmbientMode, 'off'>,
	color: string,
): () => void {
	const canvas = document.createElement('canvas');
	canvas.style.cssText = 'display:block;width:100%;height:100%';
	host.append(canvas);
	// WebGL2, as three.js ran these: the cloud shader's loops are not GLSL ES 1.0.
	const gl = canvas.getContext('webgl2', { alpha: true, antialias: false });
	if (!gl) return () => canvas.remove();
	const shader = (type: number, text: string) => {
		const s = gl.createShader(type)!;
		gl.shaderSource(s, text);
		gl.compileShader(s);
		return s;
	};
	const prog = gl.createProgram()!;
	gl.attachShader(
		prog,
		shader(
			gl.VERTEX_SHADER,
			`#version 300 es\n#define attribute in\n#define varying out\n${VERT}`,
		),
	);
	gl.attachShader(
		prog,
		shader(
			gl.FRAGMENT_SHADER,
			`#version 300 es\nprecision highp float;\nout highp vec4 fragColor;\n#define gl_FragColor fragColor\n#define varying in\n${FRAG[mode]}`,
		),
	);
	gl.linkProgram(prog);
	if (!gl.getProgramParameter(prog, gl.LINK_STATUS))
		return () => canvas.remove();
	gl.useProgram(prog);
	gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
	gl.bufferData(
		gl.ARRAY_BUFFER,
		new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]),
		gl.STATIC_DRAW,
	);
	const pos = gl.getAttribLocation(prog, 'position');
	gl.enableVertexAttribArray(pos);
	gl.vertexAttribPointer(pos, 2, gl.FLOAT, false, 0, 0);
	gl.enable(gl.BLEND);
	gl.blendFuncSeparate(
		gl.SRC_ALPHA,
		gl.ONE_MINUS_SRC_ALPHA,
		gl.ONE,
		gl.ONE_MINUS_SRC_ALPHA,
	);
	const at = (name: string) => gl.getUniformLocation(prog, name);
	const uTime = at('uTime');
	const iTime = at('iTime');
	const uIntensity = at('uIntensity');
	const iResolution = at('iResolution');
	gl.uniform3fv(at('uColor'), rgb(color));

	const fit = () => {
		const dpr = Math.min(devicePixelRatio || 1, 2);
		canvas.width = Math.max(1, Math.round(canvas.clientWidth * dpr));
		canvas.height = Math.max(1, Math.round(canvas.clientHeight * dpr));
		gl.viewport(0, 0, canvas.width, canvas.height);
		gl.uniform2f(iResolution, canvas.width, canvas.height);
	};
	const ro = new ResizeObserver(fit);
	ro.observe(canvas);
	fit();

	const t0 = performance.now();
	let intensity = 0;
	let frame = 0;
	const draw = (now: number) => {
		const t = (now - t0) / 1000;
		intensity += (1 - intensity) * 0.05;
		gl.uniform1f(uTime, t);
		gl.uniform1f(iTime, t);
		gl.uniform1f(uIntensity, intensity);
		gl.clearColor(0, 0, 0, 0);
		gl.clear(gl.COLOR_BUFFER_BIT);
		gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
		frame = requestAnimationFrame(draw);
	};
	frame = requestAnimationFrame(draw);
	return () => {
		cancelAnimationFrame(frame);
		ro.disconnect();
		gl.getExtension('WEBGL_lose_context')?.loseContext();
		canvas.remove();
	};
}

function noise(ctx: AudioContext, secs: number): AudioBufferSourceNode {
	const buf = ctx.createBuffer(1, ctx.sampleRate * secs, ctx.sampleRate);
	const data = buf.getChannelData(0);
	for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1;
	const src = ctx.createBufferSource();
	src.buffer = buf;
	src.loop = true;
	return src;
}

/** Synthesised: rain is noise through a bandpass, the ocean low noise swelling on a slow LFO. */
function sound(mode: Exclude<AmbientMode, 'off'>, volume: number) {
	if (mode === 'clouds') return { level: (_v: number) => {}, stop: () => {} };
	const ctx = new AudioContext();
	void ctx.resume();
	const gain = ctx.createGain();
	const level = (v: number) => {
		gain.gain.value = (v / 100) * 0.25;
	};
	level(volume);
	gain.connect(ctx.destination);
	const filter = ctx.createBiquadFilter();
	const src = noise(ctx, mode === 'rain' ? 2 : 4);
	const running: AudioScheduledSourceNode[] = [src];
	if (mode === 'rain') {
		filter.type = 'bandpass';
		filter.frequency.value = 1200;
		filter.Q.value = 0.5;
	} else {
		filter.type = 'lowpass';
		filter.frequency.value = 400;
		filter.Q.value = 0.8;
		const lfo = ctx.createOscillator();
		lfo.frequency.value = 0.12;
		const depth = ctx.createGain();
		depth.gain.value = 0.3;
		lfo.connect(depth).connect(gain.gain);
		lfo.start();
		running.push(lfo);
	}
	src.connect(filter).connect(gain);
	src.start();
	return {
		level,
		stop: () => {
			for (const n of running) n.stop();
			void ctx.close();
		},
	};
}

export interface AmbientHandle {
	setVolume: (v: number) => void;
	stop: () => void;
}

/** An effect over the stage, with its sound, until `stop`. */
export function startAmbient(
	host: HTMLElement,
	mode: Exclude<AmbientMode, 'off'>,
	color: string,
	volume: number,
): AmbientHandle {
	const unpaint = picture(host, mode, color);
	const s = sound(mode, volume);
	return {
		setVolume: s.level,
		stop: () => {
			unpaint();
			s.stop();
		},
	};
}
