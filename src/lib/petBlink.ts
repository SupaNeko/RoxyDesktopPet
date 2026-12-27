import type { LidFrame } from './petMotion';
import type { PetEmotion } from './types';

// 每只眼按外眼角、上睑中点、内眼角标定高度。轮廓沿原画眼线，留出眉毛、刘海和腮红。
type Eye = [outer: number, middle: number, inner: number, contour: string];
const eyes: Record<PetEmotion, [Eye, Eye]> = {
  calm: [
    [
      615,
      597,
      605,
      'M355 615 L372 595 L400 589 Q454 572 481 594 L483 656 Q466 683 413 675 Q376 673 355 615',
    ],
    [
      578,
      575,
      598,
      'M678 577 L659 562 L638 563 Q593 559 568 580 L564 634 Q593 675 637 652 Q666 625 678 577',
    ],
  ],
  happy: [
    [
      627,
      600,
      613,
      'M360 627 L376 602 L404 590 Q452 578 482 604 L481 647 Q465 679 417 672 Q376 670 360 627',
    ],
    [
      591,
      582,
      607,
      'M674 589 L656 572 L635 570 Q592 564 568 590 L564 633 Q587 668 628 653 Q658 643 674 589',
    ],
  ],
  angry: [
    [
      612,
      607,
      620,
      'M357 610 L372 593 Q434 594 483 609 L483 646 Q469 681 416 674 Q378 671 357 610',
    ],
    [
      580,
      591,
      618,
      'M678 578 L659 567 Q614 578 567 600 L564 633 Q594 676 632 655 Q659 640 678 578',
    ],
  ],
  battle: [
    [
      605,
      600,
      615,
      'M355 605 L375 588 Q441 580 481 603 L480 648 Q470 679 418 672 Q376 670 355 605',
    ],
    [
      573,
      581,
      610,
      'M677 570 L654 560 L636 564 Q607 566 566 596 L563 631 Q587 671 635 649 Q664 624 677 570',
    ],
  ],
  sad: [
    [
      626,
      604,
      613,
      'M356 627 L370 607 Q438 581 480 600 L483 646 Q469 678 419 670 Q379 669 356 627',
    ],
    [
      588,
      583,
      605,
      'M677 586 L657 571 Q592 565 568 592 L564 632 Q592 668 632 649 Q659 635 677 586',
    ],
  ],
  affectionate: [
    [
      630,
      605,
      614,
      'M356 630 L372 608 Q438 580 480 601 L481 644 Q461 680 414 669 Q372 666 356 630',
    ],
    [
      582,
      580,
      604,
      'M677 581 L657 566 Q595 559 568 588 L564 625 Q591 667 631 646 Q665 629 677 581',
    ],
  ],
  self_deprecating: [
    [
      628,
      615,
      613,
      'M356 626 L372 615 Q425 601 479 599 L480 644 Q466 681 416 672 Q380 664 356 626',
    ],
    [
      575,
      579,
      600,
      'M677 572 L657 565 Q604 566 567 587 L565 630 Q589 670 634 649 Q663 629 677 572',
    ],
  ],
  shy: [
    [
      631,
      614,
      617,
      'M356 630 L372 612 Q443 591 482 602 L482 646 Q468 682 418 676 Q379 670 356 630',
    ],
    [
      595,
      592,
      611,
      'M677 594 L660 582 Q607 581 568 595 L564 638 Q588 670 629 658 Q662 644 677 594',
    ],
  ],
};

// 眼睑沿弧线盖住原图，瞳孔和高光留在原位。左右眼分别绕自己的眼角合拢。
export function drawLids(ctx: CanvasRenderingContext2D, emotion: PetEmotion, frame: LidFrame) {
  if (!frame) return;
  const t = [0, 0.25, 0.52, 0.81, 1][frame];
  const mix = (a: number, b: number) => a + (b - a) * t;
  eyes[emotion].forEach(([outer, middle, inner, contour], side) => {
    ctx.save();
    const mask = new Path2D(contour);
    const x = side ? mix(665, 653) : mix(368, 383);
    const width = side ? mix(-93, -80) : mix(108, 92);
    const a = mix(outer, side ? 617 : 633);
    const b = mix(inner, side ? 630 : 645);
    const mid = mix(middle, side ? 636 : 653);
    const control = 2 * mid - (a + b) / 2;
    const skin = ctx.createLinearGradient(0, mid - 45, 0, mid + 24);
    skin.addColorStop(0, '#ffe6d0');
    skin.addColorStop(0.61, '#ffe0c5');
    skin.addColorStop(0.72, '#ffdbc0');
    skin.addColorStop(0.82, '#ffe6cf');
    skin.addColorStop(1, emotion === 'shy' ? '#ffceb1' : '#ffdfc6');
    ctx.save();
    ctx.clip(mask);
    ctx.fillStyle = skin;
    if (frame === 4) ctx.fillRect(350, 545, 340, 150);
    else {
      ctx.beginPath();
      ctx.moveTo(x - width * 0.15, 545);
      ctx.lineTo(x - width * 0.15, a + 12);
      ctx.lineTo(x, a);
      ctx.quadraticCurveTo(x + width / 2, control, x + width, b);
      ctx.lineTo(x + width * 1.15, b + 18);
      ctx.lineTo(x + width * 1.15, 545);
      ctx.fill();

      // 下眼睑只在合眼后半段略微上提，最后一帧不留下突然消失的大块瞳孔。
      const bottom = (side ? 658 : 675) - 20 * t * t;
      ctx.beginPath();
      ctx.moveTo(x - width * 0.12, bottom - 22);
      ctx.quadraticCurveTo(x + width / 2, bottom + 22, x + width * 1.12, bottom - 22);
      ctx.lineTo(x + width * 1.12, 690);
      ctx.lineTo(x - width * 0.12, 690);
      ctx.fillStyle = emotion === 'shy' ? '#ffccb0' : '#ffe0c5';
      ctx.fill();
    }
    // 睫毛伸进了两侧头发，沿原画轮廓补齐被遮住的一小截发丝。
    const fringe = new Path2D(
      side
        ? 'M648 545 Q661 562 668 580 C669 609 658 650 635 666 L700 675 V545Z'
        : 'M381 565 Q369 590 364 612 Q369 652 396 680 L344 677 V565Z',
    );
    ctx.fillStyle = side ? '#5779d6' : '#6589df';
    ctx.fill(fringe);
    ctx.lineWidth = 3.8;
    ctx.strokeStyle = '#100c19';
    ctx.stroke(fringe);
    ctx.restore();
    // 用两条不同曲率的弧线收出眼尾，合眼时睫毛更细。
    ctx.translate(x, a);
    ctx.scale(width / 100, 1);
    const thickness = mix(15, 9);
    const ink = ctx.createLinearGradient(0, 0, 100, 0);
    ink.addColorStop(0, '#52270f');
    ink.addColorStop(0.4, '#170f0e');
    ink.addColorStop(1, '#442010');
    ctx.fillStyle = ink;
    ctx.beginPath();
    ctx.moveTo(-6, -3);
    ctx.quadraticCurveTo(46, control - a - thickness, 100, b - a);
    ctx.quadraticCurveTo(55, control - a + thickness, 8, 6);
    ctx.lineTo(-3, 8);
    ctx.lineTo(2, 3);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  });
}

// 抱膝时头向一侧偏，眼角、睫毛和刘海都按坐姿末帧的 640 × 640 坐标单独标定。
// 轮廓只覆盖眼睛，不改动眉毛、鼻尖和两侧头发。
const seatedEyes = [
  {
    outline: 'M210 339 L216 333 L222 331 L226 328 Q244 320 251 329 L250 344 Q247 356 228 352 Q216 350 212 342Z',
    open: [212, 340, 232, 326, 249, 329],
    shut: [216, 341, 232, 350, 248, 337],
    bottom: 352,
  },
  {
    outline: 'M317 313 L314 320 Q313 334 301 338 Q283 344 279 326 Q280 312 302 310 L311 310Z',
    open: [315, 314, 294, 310, 281, 323],
    shut: [311, 321, 299, 335, 282, 328],
    bottom: 339,
  },
];

export function drawSeatedLids(ctx: CanvasRenderingContext2D, frame: LidFrame) {
  if (!frame) return;
  const t = [0, 0.27, 0.54, 0.81, 1][frame];
  for (const eye of seatedEyes) {
    const [x, y, cx, cy, endX, endY] = eye.open.map((a, i) => a + (eye.shut[i] - a) * t);
    const side = Math.sign(endX - x);
    const skin = ctx.createLinearGradient(0, eye.bottom - 26, 0, eye.bottom + 2);
    skin.addColorStop(0, '#ffdec9');
    skin.addColorStop(0.62, '#ffdcc6');
    skin.addColorStop(1, '#ffe1cc');
    ctx.save();
    ctx.clip(new Path2D(eye.outline));
    ctx.fillStyle = skin;
    if (frame === 4) ctx.fillRect(208, 309, 112, 46);
    else {
      ctx.beginPath();
      ctx.moveTo(x - 8 * side, 309);
      ctx.lineTo(x - 8 * side, y + 12);
      ctx.lineTo(x, y);
      ctx.quadraticCurveTo(cx, cy, endX, endY);
      ctx.lineTo(endX + 5 * side, endY + 6);
      ctx.lineTo(endX + 5 * side, 309);
      ctx.fill();
      const lower = eye.bottom - 9 * t * t;
      ctx.beginPath();
      ctx.moveTo(x - 5 * side, lower - 6);
      ctx.quadraticCurveTo(cx, lower + 7, endX + 5 * side, lower - 7);
      ctx.lineTo(endX + 5 * side, 355);
      ctx.lineTo(x - 5 * side, 355);
      ctx.fill();
    }
    // 擦掉睫毛与鬓发交叠处时补回脸侧的发丝，避免闭眼后肤色溢到蓝色头发上。
    const hair = new Path2D(
      side > 0
        ? 'M207 324 Q210 338 215 346 L205 349Z'
        : 'M307 306 Q317 317 312 329 L323 329 L323 306Z',
    );
    ctx.fillStyle = side > 0 ? '#6686dc' : '#5674d2';
    ctx.strokeStyle = '#342238';
    ctx.lineWidth = 1.15;
    ctx.fill(hair);
    ctx.stroke(hair);
    ctx.restore();
    const lash = 5.3 - t * 2.4;
    ctx.fillStyle = '#311916';
    ctx.beginPath();
    ctx.moveTo(x - side * 2.6, y - 1.6);
    ctx.lineTo(x + side * 1.6, y - 0.6);
    ctx.quadraticCurveTo(cx, cy - lash, endX, endY);
    ctx.quadraticCurveTo(cx, cy + lash, x + side * 1.8, y + 1.6);
    ctx.closePath();
    ctx.fill();
  }
}
