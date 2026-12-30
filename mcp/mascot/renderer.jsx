import { useLayoutEffect, useRef } from 'react';
import { createRoot, extend, useFrame, useThree } from '@react-three/fiber';
import { CapsuleGeometry, Color, ConeGeometry, CylinderGeometry, DirectionalLight,
  ExtrudeGeometry, Group, HemisphereLight, Mesh, SphereGeometry, TorusGeometry } from 'three';
import { MascotModel } from 'mascotkit/MascotModel';

extend({ CapsuleGeometry, ConeGeometry, CylinderGeometry, DirectionalLight,
  ExtrudeGeometry, Group, HemisphereLight, Mesh, SphereGeometry, TorusGeometry });

// All models share one offscreen WebGL context. Only directory cards and the
// editor stay in the scene. Board avatars and form controls take one snapshot.
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const views = new Map();
let renderer, nextId = 0, scheduled = false;

async function studio() {
  const root = createRoot(document.createElement('canvas'));
  await root.configure({
    size: { width: 448, height: 448, top: 0, left: 0 }, dpr: 1,
    orthographic: true, camera: { zoom: 145, position: [0, 0, 8] },
    flat: true, frameloop: 'never', gl: { antialias: true, alpha: true },
  });
  return root;
}

function Figure({ view, motion }) {
  const { canvas, config: { species, mood, color }, live, phase } = view;
  const model = useRef();
  const base = new Color(color);
  const light = base.r * 0.21 + base.g * 0.72 + base.b * 0.07;
  const eyes = view.focus === 'mood';
  const offset = { drop: -0.22, ghost: 0.15 }[species] || 0;
  // Positive priority draws one isolated character after MascotKit updates its meshes.
  useFrame(({ gl, scene, camera, clock }) => {
    if (!views.has(canvas)) return;
    if (live) {
      if (!canvas.isConnected || canvas.closest('dialog:not([open])')) {
        views.delete(canvas);
        refresh();
        return;
      }
      const rect = canvas.getBoundingClientRect();
      if (!rect.width || rect.bottom < 0 || rect.top > innerHeight) return;
      if (motion && canvas.width === 300 && document.querySelector('dialog[open]')) return;
    }
    const t = clock.elapsedTime + phase;
    const moving = live && motion;
    const figure = model.current;
    figure.position.y = offset + (moving ? 0.07 * Math.sin(t * 2.1) : 0);
    figure.rotation.set(0.12, view.yaw + (moving ? 0.21 * Math.sin(t * 1.12) : 0),
      moving ? 0.065 * Math.sin(t * 1.5) : 0);
    figure.visible = true;
    gl.render(scene, camera);
    figure.visible = false;
    const ctx = canvas.getContext('2d');
    ctx.globalCompositeOperation = 'copy';
    ctx.drawImage(gl.domElement, 0, 0, canvas.width, canvas.height);
    if (!live) {
      view.done();
      views.delete(canvas);
      refresh();
    }
  }, 1);
  return (
    <group ref={model} visible={false} scale={live ? 1.04 : 1.16}>
      <MascotModel species={species} mood={mood} color={color} accessory="none"
        ink={light < 0.145 ? '#f9f7f4' : '#202035'} blink={live && motion ? phase : false}
        mouth={false} cheeks={false} eyeSize={eyes ? 1.65 : 1.17} eyeGap={eyes ? 1.22 : 1.04} />
    </group>
  );
}

function Studio({ batch, motion }) {
  const advance = useThree(state => state.advance);
  useLayoutEffect(() => {
    let frame, last = -Infinity;
    function tick(now) {
      if (now - last >= 40) {
        last = now;
        advance(motion ? now / 1000 : 0, false);
      }
      if (motion && views.size) frame = requestAnimationFrame(tick);
    }
    // WebKit suspends animation frames for occluded windows. Draw the initial
    // pose at commit time even if the directory opens behind another window.
    tick(performance.now());
    return () => cancelAnimationFrame(frame);
  }, [batch, motion, advance]);
  return <>
    <hemisphereLight args={['#ffffff', '#beb5da', 1.65]} />
    <directionalLight position={[-3, 4, 4]} intensity={1.95} />
    <directionalLight position={[3, 2, -4]} intensity={1.2} />
    {batch.map(view => <Figure key={view.id} view={view} motion={motion} />)}
  </>;
}

function refresh() {
  if (scheduled || !renderer) return;
  scheduled = true;
  queueMicrotask(async () => {
    const root = await renderer;
    scheduled = false;
    root.render(views.size ? <Studio batch={[...views.values()]} motion={!reduced.matches} /> : null);
  });
}
reduced.addEventListener('change', refresh);

export async function paint(canvas, config, yaw, focus) {
  renderer ??= studio();
  await renderer;
  const existing = views.get(canvas);
  if (existing) {
    existing.yaw = yaw;
    if (reduced.matches) refresh();
    return;
  }
  const live = canvas.width > 96;
  const view = { canvas, config, yaw, focus, live, id: ++nextId, phase: nextId * 2.23 };
  const snapshot = live ? null : new Promise(resolve => { view.done = resolve; });
  views.set(canvas, view);
  refresh();
  return snapshot;
}
