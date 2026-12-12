/* editor/curves.js — 多点曲线编辑器（RGB 复合 + R/G/B） */

import { curveToLut } from './params.js';
import { chartColors, hairlineColors } from '../core/theme.js';

export class CurveEditor {
  constructor(canvas, { getPoints, onChange }) {
    this.canvas = canvas;
    this.getPoints = getPoints;
    this.onChange = onChange;
    this.channel = 'rgb';
    this.drag = -1;

    canvas.addEventListener('pointerdown', (e) => this.onDown(e));
    canvas.addEventListener('pointermove', (e) => this.onMove(e));
    window.addEventListener('pointerup', () => this.onUp());
    canvas.addEventListener('dblclick', (e) => this.onDouble(e));
    canvas.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      this.removeAt(e);
    });
  }

  setChannel(channel) {
    this.channel = channel;
    this.draw();
  }

  points() {
    return this.getPoints(this.channel) || [];
  }

  geometry() {
    const rect = this.canvas.getBoundingClientRect();
    const width = rect.width || 260;
    const height = rect.height || 160;
    return { rect, width, height };
  }

  draw() {
    const { rect, width, height } = this.geometry();
    const dpr = window.devicePixelRatio || 1;
    if (this.canvas.width !== Math.round(width * dpr)) {
      this.canvas.width = Math.round(width * dpr);
      this.canvas.height = Math.round(height * dpr);
    }
    const ctx = this.canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const colors = chartColors();
    const hair = hairlineColors();

    ctx.strokeStyle = hair.line;
    ctx.lineWidth = 1;
    for (let i = 1; i < 4; i += 1) {
      ctx.beginPath();
      ctx.moveTo((width * i) / 4, 0);
      ctx.lineTo((width * i) / 4, height);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(0, (height * i) / 4);
      ctx.lineTo(width, (height * i) / 4);
      ctx.stroke();
    }

    ctx.strokeStyle = hair.soft;
    ctx.setLineDash([3, 4]);
    ctx.beginPath();
    ctx.moveTo(0, height);
    ctx.lineTo(width, 0);
    ctx.stroke();
    ctx.setLineDash([]);

    const lut = curveToLut(this.points());
    ctx.strokeStyle = colors[this.channel];
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    for (let i = 0; i < 256; i += 1) {
      const x = (i / 255) * width;
      const y = height - (lut[i] / 255) * height;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    const pts = this.points();
    pts.forEach(([px, py], index) => {
      const x = (px / 255) * width;
      const y = height - (py / 255) * height;
      ctx.beginPath();
      ctx.arc(x, y, this.drag === index ? 5 : 3.2, 0, Math.PI * 2);
      ctx.fillStyle = this.drag === index ? hair.accent : colors[this.channel];
      ctx.fill();
    });

    void rect;
  }

  eventPoint(e) {
    const { rect, width, height } = this.geometry();
    const x = ((e.clientX - rect.left) / width) * 255;
    const y = (1 - (e.clientY - rect.top) / height) * 255;
    return { x: Math.max(0, Math.min(255, x)), y: Math.max(0, Math.min(255, y)) };
  }

  nearest(point) {
    const pts = this.points();
    let best = -1;
    let dist = 12;
    const { width, height } = this.geometry();
    pts.forEach(([px, py], i) => {
      const dx = ((px - point.x) / 255) * width;
      const dy = ((py - point.y) / 255) * height;
      const d = Math.hypot(dx, dy);
      if (d < dist) {
        dist = d;
        best = i;
      }
    });
    return best;
  }

  onDown(e) {
    const point = this.eventPoint(e);
    const index = this.nearest(point);
    if (index >= 0) {
      this.drag = index;
      this.canvas.setPointerCapture(e.pointerId);
    } else {
      const pts = [...this.points(), [point.x, point.y]].sort((a, b) => a[0] - b[0]);
      this.emit(pts);
      this.drag = pts.findIndex((p) => p[0] === point.x && p[1] === point.y);
      this.canvas.setPointerCapture(e.pointerId);
    }
    this.draw();
  }

  onMove(e) {
    if (this.drag < 0) return;
    const point = this.eventPoint(e);
    const pts = this.points().map((p, i) => (i === this.drag ? [point.x, point.y] : p));
    pts.sort((a, b) => a[0] - b[0]);
    this.emit(pts);
    this.draw();
  }

  onUp() {
    if (this.drag < 0) return;
    this.drag = -1;
    this.onChange(this.points(), true);
    this.draw();
  }

  onDouble(e) {
    const index = this.nearest(this.eventPoint(e));
    if (index < 0) return;
    const pts = this.points().filter((_, i) => i !== index);
    if (pts.length >= 2) {
      this.emit(pts);
      this.draw();
    }
  }

  removeAt(e) {
    const index = this.nearest(this.eventPoint(e));
    if (index < 0) return;
    const pts = this.points().filter((_, i) => i !== index);
    if (pts.length >= 2) {
      this.emit(pts);
      this.draw();
    }
  }

  emit(pts) {
    this.onChange(pts, false);
  }
}
