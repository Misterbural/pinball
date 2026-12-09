import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';

export const CAMERA_PRESETS = ['standing', 'topdown', 'orbit', 'cabinet'];

export class CameraRig {
  constructor(domElement, dimensions = { width: 0.51435, length: 1.0668 }) {
    this.domElement = domElement;
    this.width = dimensions.width || 0.51435;
    this.length = dimensions.length || 1.0668;

    this.preset = 'standing';
    this.fov = 44;
    this.eyeHeightM = 1.80;
    this.pitchOffsetDeg = 0;

    const aspect = Math.max(0.1, domElement.clientWidth / Math.max(1, domElement.clientHeight));

    this.perspCamera = new THREE.PerspectiveCamera(this.fov, aspect, 0.04, 30);
    this.orthoCamera = new THREE.OrthographicCamera(-0.4, 0.4, 0.6, -0.6, 0.04, 20);

    this.orbitControls = new OrbitControls(this.perspCamera, domElement);
    this.orbitControls.enableDamping = true;
    this.orbitControls.dampingFactor = 0.08;
    this.orbitControls.minDistance = 0.25;
    this.orbitControls.maxDistance = 4.0;
    this.orbitControls.maxPolarAngle = Math.PI * 0.495;
    this.orbitControls.target.set(0, 0.02, 0.04);
    this.orbitControls.enabled = false;

    this.raycaster = new THREE.Raycaster();
    this._plane = new THREE.Plane(new THREE.Vector3(0, 1, 0), 0);
    this._hit = new THREE.Vector3();

    this.applyPreset('standing');
  }

  setDimensions(dimensions) {
    this.width = dimensions.width || 0.51435;
    this.length = dimensions.length || 1.0668;
    this.resize(this.domElement.clientWidth, this.domElement.clientHeight);
    if (this.preset !== 'orbit') {
      this._updatePresetPose();
    }
  }

  getActiveCamera() {
    return this.preset === 'cabinet' ? this.orthoCamera : this.perspCamera;
  }

  setFov(fovDeg) {
    this.fov = Math.max(30, Math.min(75, fovDeg));
    this.perspCamera.fov = this.fov;
    this.perspCamera.updateProjectionMatrix();
    if (this.preset !== 'orbit') {
      this._updatePresetPose();
    }
  }

  setEyeHeight(heightM) {
    this.eyeHeightM = Math.max(1.5, Math.min(2.0, heightM));
    if (this.preset === 'standing') {
      this._updatePresetPose();
    }
  }

  setPitchOffset(deg) {
    this.pitchOffsetDeg = Math.max(-15, Math.min(15, deg));
    if (this.preset !== 'orbit') {
      this._updatePresetPose();
    }
  }

  applyPreset(preset) {
    if (!CAMERA_PRESETS.includes(preset)) return;
    this.preset = preset;
    this.orbitControls.enabled = preset === 'orbit';

    if (preset === 'orbit') {
      // Seed orbit target gently near playfield center while preserving current view
      this.orbitControls.target.set(0, 0.02, 0.04);
      this.orbitControls.update();
    } else {
      this._updatePresetPose();
    }
    this.resize(this.domElement.clientWidth, this.domElement.clientHeight);
  }

  _updatePresetPose() {
    const W = this.width;
    const L = this.length;
    const pitchRad = THREE.MathUtils.degToRad(this.pitchOffsetDeg);

    if (this.preset === 'standing') {
      // Cabinet drain edge is ~0.90 m off floor; eye sits behind drain at Z_3d > L/2
      const eyeAbovePlayfield = Math.max(0.48, this.eyeHeightM - 0.88);
      const standBackZ = L * 0.5 + 0.44;
      this.perspCamera.up.set(0, 1, 0);
      this.perspCamera.position.set(0, eyeAbovePlayfield, standBackZ);

      const baseTarget = new THREE.Vector3(0, 0.02, 0.04);
      const offset = baseTarget.clone().sub(this.perspCamera.position);
      const cosP = Math.cos(pitchRad);
      const sinP = Math.sin(pitchRad);
      const rotY = offset.y * cosP - offset.z * sinP;
      const rotZ = offset.y * sinP + offset.z * cosP;
      offset.y = rotY;
      offset.z = rotZ;
      this.perspCamera.lookAt(this.perspCamera.position.clone().add(offset));
    } else if (this.preset === 'topdown') {
      const halfSpan = (L * 0.56);
      const fovRad = THREE.MathUtils.degToRad(this.fov);
      const dist = halfSpan / Math.tan(fovRad * 0.5);
      this.perspCamera.up.set(0, 0, -1);
      const zShift = Math.sin(pitchRad) * 0.55;
      this.perspCamera.position.set(0, dist, zShift);
      this.perspCamera.lookAt(0, 0.01, 0);
    } else if (this.preset === 'cabinet') {
      this.orthoCamera.up.set(0, 0, -1);
      this.orthoCamera.position.set(0, 2.0, 0);
      this.orthoCamera.lookAt(0, 0, 0);
      this._updateOrthoFrustum(
        this.domElement.clientWidth || 1280,
        this.domElement.clientHeight || 720
      );
    }
  }

  _updateOrthoFrustum(viewW, viewH) {
    const aspect = Math.max(0.1, viewW / Math.max(1, viewH));
    const padW = this.width * 1.12;
    const padL = this.length * 1.07;

    let halfW = padW * 0.5;
    let halfH = padL * 0.5;

    if (aspect > padW / padL) {
      halfW = halfH * aspect;
    } else {
      halfH = halfW / aspect;
    }

    this.orthoCamera.left = -halfW;
    this.orthoCamera.right = halfW;
    this.orthoCamera.top = halfH;
    this.orthoCamera.bottom = -halfH;
    this.orthoCamera.updateProjectionMatrix();
  }

  resize(viewW, viewH) {
    if (!viewW || !viewH) return;
    const aspect = Math.max(0.1, viewW / viewH);
    this.perspCamera.aspect = aspect;
    this.perspCamera.updateProjectionMatrix();
    this._updateOrthoFrustum(viewW, viewH);
    if (this.preset === 'topdown') {
      this._updatePresetPose();
    }
  }

  update() {
    if (this.preset === 'orbit' && this.orbitControls.enabled) {
      this.orbitControls.update();
    }
  }

  /**
   * Raycasts normalized device coords [-1, 1] onto playfield height plane `pz` (meters),
   * returning canonical playfield coordinates `{ x, y, z }`.
   */
  raycastPlayfield(ndcX, ndcY, pz = 0.0135) {
    const cam = this.getActiveCamera();
    this.raycaster.setFromCamera(new THREE.Vector2(ndcX, ndcY), cam);
    this._plane.set(new THREE.Vector3(0, 1, 0), -pz);
    const hit = this.raycaster.ray.intersectPlane(this._plane, this._hit);
    if (!hit) return null;

    const px = hit.x + 0.5 * this.width;
    const py = 0.5 * this.length - hit.z;
    return {
      x: Math.max(0.014, Math.min(this.width - 0.014, px)),
      y: Math.max(0.02, Math.min(this.length - 0.02, py)),
      z: pz,
    };
  }
}
