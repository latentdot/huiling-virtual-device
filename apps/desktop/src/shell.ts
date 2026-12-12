// The case and the controls share the same orthographic space. Units are
// CSS ems in the face layer and model units here, y positive down, z forward.
export const materials = {
  porcelain: { name: '瓷白', color: [1, 0.997, 0.99] },
  glacier: { name: '雾蓝', color: [0.73, 0.835, 1] },
  graphite: { name: '石墨灰', color: [0.235, 0.265, 0.32] },
} as const
export type Finish = keyof typeof materials
export type View = { yaw: number; pitch: number }
export const original: View = { yaw: -19, pitch: -10 }

const vertex = `
attribute vec3 point;
attribute vec3 normal;
uniform vec2 angle;
varying vec3 p;
varying vec3 norm;
varying vec3 view;
vec3 rotate(vec3 v) {
  vec2 s=sin(angle), c=cos(angle);
  vec3 a=vec3(c.x*v.x+s.x*v.z,v.y,c.x*v.z-s.x*v.x);
  return vec3(a.x,c.y*a.y-s.y*a.z,s.y*a.y+c.y*a.z);
}
void main() {
  p=point;
  view=rotate(point);
  norm=rotate(normal);
  gl_Position=vec4(view * vec3(1./260.,-1./248.,-1./320.),1.);
}`

const fragment = `
precision highp float;
varying vec3 norm;
varying vec3 p;
varying vec3 view;
uniform vec3 finish;
float pill(vec2 pos,vec2 span) {
  return length(pos-clamp(pos,-span,span));
}
void main() {
  vec3 n=normalize(norm);
  vec3 light=normalize(vec3(-.52,-.77,.56));
  float key=dot(n,light);
  float base=.751+.215*key+.064*n.z-.000265*view.y-.00013*view.x;
  float rim=pow(1.-clamp(n.z,0.,1.),4.);
  float glint=pow(max(dot(n,normalize(light+vec3(0.,0.,1.))),0.),24.);
  vec3 color=finish*base + vec3(.015,.024,.041)*(1.-key)
           + .09*glint + rim*.115 + .05*max(n.y,0.);
  // Mold parting line and a slightly cooler rear shell.
  color*=1.-.047*(1.-smoothstep(-7.,-5.,p.z));
  color+=.044*(1.-smoothstep(.25,1.85,abs(p.z+3.8)));
  color*=1.-.19*(1.-smoothstep(.4,2.55,abs(p.z+6.)));
  // Two recessed microphone ports along the upper edge.
  if (p.y < -183.) {
    float hole=length(vec2(abs(p.x)-84.,p.z-9.));
    color=mix(vec3(.14,.16,.2),color,smoothstep(2.,3.1,hole));
  }
  // Small inset acoustic vents on both sides.
  if (abs(p.x)>162. && abs(p.y)<98.) {
    vec2 uv=vec2(p.z-12.,p.y+6.);
    uv.y-=clamp(floor(uv.y/9.+.5),-2.,2.)*9.;
    float d=pill(uv,vec2(6.,0.));
    color+=.13*(1.-smoothstep(1.,2.7,pill(uv-vec2(0.,.9),vec2(6.,0.))));
    color=mix(vec3(.18,.2,.25)*finish,color,smoothstep(1.22,2.3,d));
  }
  // Fine matte grain, anchored to the object so it does not swim on drag.
  float grain=fract(sin(dot(floor(p*1.25),vec3(7.1,19.2,3.7)))*2134.2);
  gl_FragColor=vec4(color+(grain-.5)*.018,1.);
}`

// Sweep the four corner arcs along a rounded front bevel, straight wall and
// rear bevel. The end-cap fans use the same vertices as the last rings.
function geometry() {
  const data: number[] = []
  const indices: number[] = []
  const steps = 22
  const count = (steps + 1) * 4
  function ring(z: number, slope: number) {
    const start = data.length / 6
    const r = 42 + 34 * Math.cos(slope)
    for (let i = 0; i < 4; i++) {
      for (let j = 0; j <= steps; j++) {
        const a = ((i + j / steps) * Math.PI) / 2
        const x = Math.cos(a),
          y = Math.sin(a)
        data.push(
          (i === 0 || i === 3 ? 87 : -87) + r * x,
          (i < 2 ? 108 : -108) + r * y,
          z,
          x * Math.cos(slope),
          y * Math.cos(slope),
          Math.sin(slope),
        )
        if (start) {
          const u = data.length / 6 - 1,
            v = start + ((u - start + 1) % count)
          indices.push(u, v, u - count, v, v - count, u - count)
        }
      }
    }
    return start
  }
  for (const side of [-1, 1]) {
    let offset = 0
    for (let k = 0; k <= steps; k++) {
      const t = ((side === -1 ? k - steps : k) * Math.PI) / (2 * steps)
      const start = ring(28 * side + 34 * Math.sin(t), t)
      if (Math.abs(t) > 1.57) offset = start
    }
    for (let i = 1; i < count - 1; i++) indices.push(offset, offset + i, offset + i + 1)
  }
  return { vertices: new Float32Array(data), indices: new Uint16Array(indices) }
}

export function createShell(canvas: HTMLCanvasElement) {
  const gl = canvas.getContext('webgl', {
    antialias: true,
    alpha: true,
    powerPreference: 'low-power',
  })
  if (!gl) return
  const program = gl.createProgram()
  if (!program) return
  function attach(type: number, source: string) {
    const shader = gl!.createShader(type)
    if (!shader) return
    gl!.shaderSource(shader, source)
    gl!.compileShader(shader)
    gl!.attachShader(program!, shader)
    gl!.deleteShader(shader)
  }
  attach(gl.VERTEX_SHADER, vertex)
  attach(gl.FRAGMENT_SHADER, fragment)
  gl.linkProgram(program)
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program)
    return
  }
  gl.useProgram(program)
  const mesh = geometry()
  const positions = gl.createBuffer(),
    faces = gl.createBuffer()
  gl.bindBuffer(gl.ARRAY_BUFFER, positions)
  gl.bufferData(gl.ARRAY_BUFFER, mesh.vertices, gl.STATIC_DRAW)
  for (const [name, offset] of [
    ['point', 0],
    ['normal', 12],
  ] as const) {
    const location = gl.getAttribLocation(program, name)
    gl.enableVertexAttribArray(location)
    gl.vertexAttribPointer(location, 3, gl.FLOAT, false, 24, offset)
  }
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, faces)
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, mesh.indices, gl.STATIC_DRAW)
  gl.enable(gl.DEPTH_TEST)
  const angle = gl.getUniformLocation(program, 'angle')
  const tint = gl.getUniformLocation(program, 'finish')
  return {
    draw(view: View, finish: Finish) {
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT)
      gl.uniform2f(angle, (view.yaw * Math.PI) / 180, (view.pitch * Math.PI) / 180)
      const [r, g, b] = materials[finish].color
      gl.uniform3f(tint, r, g, b)
      gl.drawElements(gl.TRIANGLES, mesh.indices.length, gl.UNSIGNED_SHORT, 0)
    },
    dispose() {
      gl.deleteProgram(program)
      gl.deleteBuffer(positions)
      gl.deleteBuffer(faces)
    },
  }
}
