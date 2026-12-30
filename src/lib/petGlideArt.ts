import baseUrl from '../assets/pet/glide/base.webp';
import type { HeadPlayback } from './petHead';
import type { GlidePose, BraidPose } from './petGlideMotion';

type Context = CanvasRenderingContext2D;
type Paint = string | CanvasGradient;

export async function loadGlideArt() {
  const core = new Image();
  core.src = baseUrl;
  await core.decode();
  if (core.naturalWidth !== 768 || core.naturalHeight !== 500) throw Error('Q 版底图尺寸无效');
  return glideActor(core);
}

// 1536 × 1024 第二稿的原始坐标。脸、前发和两侧鬓发用原稿作为固定画层。
// 眨眼时画眼睑的遮挡，虹膜大小不变。呆毛和辫梢在自己的关节空间绘制。
function glideActor(core: HTMLImageElement) {
  const PI = Math.PI;
  const path = (s: string) => new Path2D(s);
  const fill = (c: Context, p: Path2D | string, ink: Paint) => {
    c.fillStyle = ink;
    c.fill(typeof p === 'string' ? path(p) : p);
  };
  const disk = (
    c: Context,
    x: number,
    y: number,
    a: number,
    b: number,
    color: Paint,
    angle = 0,
  ) => {
    c.beginPath();
    c.ellipse(x, y, a, b, angle, 0, 2 * PI);
    c.fillStyle = color;
    c.fill();
  };
  function gradient(c: Context, x: number, y: number, X: number, Y: number, ...stops: string[]) {
    const g = c.createLinearGradient(x, y, X, Y);
    stops.forEach((v, i) => g.addColorStop(i / (stops.length - 1), v));
    return g;
  }
  const ink = '#1e1e6e',
    hair = '#7c8ef0',
    shade = '#4856c6',
    ribbon = '#202143';
  // 眼睑在远、近侧的弧度和眼角位置略有不同。每一对是睁、闭两种轮廓。
  const eyes = [
    {
      sclera: 'M650 704 Q648 793 708 807 C779 816 802 769 794 702 Z',
      iris: [712, 740, 47, 68, 34, -0.085],
      glint: [675, 731, 11],
      upper: [
        [
          638, 704, 667, 685, 769, 681, 800, 695, 790, 694, 800, 700, 805, 713, 769, 710, 703, 712,
          655, 721, 654, 741, 662, 758, 642, 740, 638, 704,
        ],
        [
          655, 766, 689, 784, 737, 792, 786, 770, 784, 773, 782, 779, 778, 781, 742, 802, 702, 798,
          674, 784, 670, 783, 667, 782, 660, 774, 655, 766,
        ],
      ],
    },
    {
      sclera: 'M945 696 C942 762 954 803 1007 804 Q1109 811 1120 700 Z',
      iris: [1000, 733, 54, 72, 45, -0.035],
      glint: [960, 720, 12],
      upper: [
        [
          1158, 698, 1098, 676, 974, 669, 933, 690, 946, 688, 939, 693, 929, 708, 974, 701, 1074,
          703, 1117, 711, 1117, 740, 1107, 759, 1127, 737, 1136, 714,
        ],
        [
          1128, 763, 1079, 784, 1006, 791, 956, 767, 957, 770, 961, 776, 965, 778, 1016, 801, 1078,
          794, 1111, 777, 1111, 777, 1110, 778, 1117, 774, 1121, 770,
        ],
      ],
    },
  ];
  function drawEye(c: Context, i: 0 | 1, p: GlidePose) {
    const eye = eyes[i];
    const b = i ? p.blinkR : p.blink;
    const [a, z] = eye.upper;
    const u = a.map((v, k) => v + (z[k] - v) * b);
    const [
      x0,
      y0,
      x1,
      y1,
      x2,
      y2,
      x3,
      y3,
      x4,
      y4,
      x5,
      y5,
      x6,
      y6,
      x7,
      y7,
      x8,
      y8,
      x9,
      y9,
      xA,
      yA,
      xB,
      yB,
      xC,
      yC,
      xD,
      yD,
    ] = u;
    const contour = `M${x6} ${y6} C${x7} ${y7} ${x8} ${y8} ${x9} ${y9}`;
    if (b < 0.997) {
      c.save();
      c.clip(path(eye.sclera));
      // 下眼缘在闭眼末尾略向上抬，眼珠由上眼睑逐渐遮住。
      const lower = 1 - (1 - b) ** 0.85;
      const outer = i ? 1138 : 644,
        inner = i ? 925 : 813;
      const yy = 839 - 76 * lower;
      c.clip(
        path(
          `${contour} L${outer} ${y9} L${outer} ${yy} Q${(outer + inner) / 2} ${yy + 41} ${inner} ${yy} L${inner} ${y6}Z`,
        ),
      );
      c.fillStyle = '#fcf9f8';
      c.fillRect(607, 661, 600, 200);
      c.save();
      c.translate(0, 21 - 6 * b);
      fill(c, contour + ' L' + outer + ' ' + y9 + 'V589 H' + inner + ' V' + y6 + 'Z', '#d9d5e5');
      c.restore();
      const [cx, cy, rx, ry, span, angle] = eye.iris;
      const dx = span * p.look,
        dy = p.lookY + 1.5 * b;
      const x = cx + dx,
        y = cy + dy;
      c.save();
      c.translate(x, y);
      c.rotate(angle);
      disk(c, 0, 0, rx, ry, gradient(c, 0, -62, 0, 73, '#16246b', '#18368c', '#2049a6'));
      c.clip();
      disk(c, 0, 0, rx - 6, ry - 4, gradient(c, 0, -44, 0, 62, '#193791', '#1e4bb0', '#2274d9'));
      c.clip();
      disk(
        c,
        0,
        ry * 0.76,
        rx,
        ry * 0.67,
        gradient(c, 0, 6, 0, 69, '#3a84e6', '#3c9df4', '#54bdf7'),
      );
      disk(c, 0, ry * 0.78, rx * 0.44, ry * 0.26, '#8adffd');
      disk(c, -0.5, 11, rx * 0.25, ry * 0.285, '#153587');
      disk(c, -0.5, 11, rx * 0.157, ry * 0.207, '#174ba8');
      c.restore();
      const [sx, sy, r] = eye.glint;
      disk(c, sx + dx, sy + dy, r, r, '#fdfcff');
      disk(c, x + rx * 0.81, y + ry * 0.51, 7, 4, 'rgba(224,254,255,.55)', -0.19);
      c.restore();
    }
    const lash = gradient(c, x0, y0, x6, y6, '#452737', '#281e36', '#261f39', '#2a2139', '#512d3b');
    fill(
      c,
      `${contour} Q${xA} ${yA} ${xB} ${yB} Q${xC} ${yC} ${xD} ${yD} L${x0} ${y0} C${x1} ${y1} ${x2} ${y2} ${x3} ${y3} L${x4} ${y4} Q${x5} ${y5} ${x6} ${y6}Z`,
      lash,
    );
  }

  function cowlick(c: Context, p: GlidePose) {
    // 固定原图发缝，横向伸出约 240 个原画像素。短弧的发梢比根部稍晚回弹。
    const u = p.stem,
      v = p.tip;
    const x = 691 + 5 * v - 3 * u,
      y = 184 + 12 * v + 8 * u;
    const top = 92 + 7 * u;
    const outer = path(`M935 248
      C957 161 894 ${top} 807 ${top}
      C748 ${top} ${x + 17} ${y - 68} ${x} ${y}
      C${x + 39} ${y - 34} 758 ${top + 50} 806 ${top + 50}
      C852 ${top + 50} 885 173 897 207
      C905 230 905 254 895 268
      C923 254 920 220 908 205 Q921 213 935 248Z`);
    fill(c, outer, ink);
    c.save();
    c.clip(outer);
    const inner = path(`M930 252
      C942 165 891 ${top + 10} 807 ${top + 10}
      C762 ${top + 10} ${x + 36} ${y - 59} ${x + 20} ${y - 25}
      C${x + 54} ${y - 47} 767 ${top + 40} 806 ${top + 40}
      C857 ${top + 40} 900 168 911 208
      C918 230 912 252 899 267 L917 258Z`);
    fill(c, inner, gradient(c, 690, 130, 931, 187, '#778aef', '#8093f3', '#7b8df0'));
    c.clip(inner);
    fill(
      c,
      `M${x + 26} ${y - 28} Q751 ${top + 37} 770 ${top + 28}
      L756 ${top + 45} Q788 ${top + 20} 834 ${top + 14}
      L808 ${top - 14} L701 ${top + 5}Z`,
      '#cfd6ff',
    );
    c.restore();
  }

  // 保持每个交叠处有足够余量，让辫节和蝴蝶结以不同的速度绕发结回摆。
  function link(c: Context, s: string, lit: string, low: string) {
    const shape = path(s);
    c.save();
    c.strokeStyle = '#202170';
    c.lineWidth = 14;
    c.lineJoin = 'round';
    c.stroke(shape);
    fill(c, shape, hair);
    c.clip(shape);
    fill(c, low, shade);
    if (lit) fill(c, lit, '#9aa7f8');
    c.restore();
  }
  function turn(c: Context, x: number, y: number, a: number) {
    c.translate(x, y);
    c.rotate(a);
    c.translate(-x, -y);
  }
  function bow(c: Context, x: number, y: number, a: number, scale: number) {
    c.save();
    c.translate(x, y);
    c.rotate(a);
    c.scale(scale, scale);
    const fabric = gradient(c, 0, -47, 8, 60, '#56536e', '#4c4a62', '#55526b');
    const petal = (s: string, shiny: string, fold: string) => {
      const q = path(s);
      c.strokeStyle = ribbon;
      c.lineWidth = 14;
      c.lineJoin = 'round';
      c.stroke(q);
      fill(c, q, fabric);
      c.save();
      c.clip(q);
      fill(c, shiny, '#605d79');
      fill(c, fold, '#33314e');
      c.restore();
    };
    petal(
      'M-13 3 C-6 -26 14 -55 32 -48 C51 -41 73 -12 63 -4 Q58 3 38 1 Q23 0 7 8Z',
      'M6 -28 Q33 -53 61 -29 L47 -61 L24 -63Z',
      'M4 6 Q36 -15 68 -6 L72 4 L20 13Z M0 5 Q10 -15 21 -16 L7 2Z',
    );
    petal(
      'M3 6 C8 13 15 47 8 58 C-2 61 -42 51 -48 48 Q-51 31 -14 4Z',
      'M-56 44 Q-37 12 -18 10 L-21 2 L-58 21Z',
      'M-9 0 Q-5 12 -13 27 Q-12 19 -17 9 L1 1 Q8 23 9 33 L11 10Z',
    );
    disk(c, 0, 0, 16, 11, ribbon, 0.45);
    disk(c, 0, 0, 11, 6, '#4d4b62', 0.45);
    c.restore();
  }
  function braidRight(c: Context, b: BraidPose) {
    c.save();
    turn(c, 1227, 831, -0.073 - 0.068 * b.root);
    link(
      c,
      'M1240 800 C1290 784 1331 820 1315 857 Q1281 879 1234 867Z',
      'M1294 806 Q1311 816 1312 830 Q1305 815 1294 816Z',
      'M1244 790 Q1274 833 1290 854 Q1301 859 1328 846 L1322 879 L1222 879 L1223 784Z',
    );
    link(
      c,
      'M1238 814 C1204 823 1195 855 1229 881 Q1249 887 1289 855 Q1283 819 1238 814Z',
      'M1210 845 Q1216 821 1245 817 L1236 814 L1211 825Z',
      'M1203 841 Q1222 888 1289 851 L1289 889 L1191 887Z',
    );
    turn(c, 1280, 869, -0.076 - 0.059 * b.ribbon);
    link(
      c,
      'M1302 864 Q1350 835 1376 868 C1384 895 1338 919 1310 923 L1286 911Z',
      'M1357 854 L1365 864 L1376 864Z',
      'M1300 880 Q1342 872 1379 884 Q1314 936 1315 893 L1295 936 L1359 936 L1393 867 L1327 843Z',
    );
    link(
      c,
      'M1340 884 C1316 846 1239 867 1238 896 C1237 925 1295 922 1315 907 Q1325 892 1340 884Z',
      'M1263 868 Q1241 890 1247 901 L1232 887Z',
      'M1231 887 Q1256 931 1313 902 Q1331 880 1356 879 L1334 926 L1229 935Z',
    );
    fill(c, 'M1307 916 Q1344 871 1382 888 Q1352 883 1332 913Z', hair);
    turn(c, 1382, 884, -0.1 * b.end);
    link(
      c,
      'M1388 893 Q1444 878 1477 905 Q1501 905 1491 917 L1479 922 Q1501 922 1482 935 Q1420 956 1388 893Z',
      'M1434 889 Q1462 895 1474 906 L1443 899Z',
      'M1398 897 L1437 908 Q1417 896 1411 890 Q1458 914 1492 909 Q1432 881 1401 889 L1393 898 Q1408 929 1432 937 Q1402 913 1404 900Z',
    );
    bow(c, 1386, 885, -0.08 + 0.072 * b.ribbon, 1.02);
    c.restore();
  }
  function braidLeft(c: Context, b: BraidPose) {
    c.save();
    turn(c, 570, 810, 0.133 + 0.092 * b.root);
    link(
      c,
      'M562 788 Q532 793 531 828 Q535 850 558 848 L586 822 Z',
      'M532 829 Q561 785 576 790 L554 780Z',
      'M562 787 Q593 831 532 842 L558 857 L597 825Z',
    );
    turn(c, 551, 857, 0.106 + 0.096 * b.ribbon);
    link(
      c,
      'M488 861 Q516 825 549 857 L569 905 Q523 931 487 883Z',
      'M490 862 Q535 819 553 854 Q514 826 492 879Z',
      'M494 875 Q522 878 536 900 Q539 925 494 881Z M501 882 Q536 823 559 858Z',
    );
    link(
      c,
      'M514 879 Q548 837 587 866 Q601 896 615 908 Q566 936 533 898Z',
      'M523 871 Q545 845 573 860 Q542 851 523 871Z',
      'M512 879 Q562 920 601 894 L620 902 L600 929 L531 920Z',
    );
    turn(c, 485, 883, 0.12 * b.end);
    fill(c, 'M479 885 Q528 880 522 934 Q494 939 479 885Z', ribbon);
    fill(c, 'M486 889 Q516 893 516 927 Q495 921 486 889Z', '#4a4960');
    c.translate(485, 882);
    c.scale(-1, 1);
    bow(c, 0, 0, 0.04 - 0.12 * b.ribbon, 1);
    c.restore();
  }

  // 大头是偏侧脸。耳廓在同一张原稿里画，近耳更宽一些，远耳向外让开呆毛。
  // 局部原点在发际线内，耳尖朝局部右上方。耳壳、内耳和绒毛绕耳根整片转动。
  const ear = {
    edge: path('M-200 29 C-165 -91 -17 -248 117 -270 Q162 -278 169 -234 C193 -97 151 90 37 145 L-80 150 Z'),
    fur: path('M-184 28 C-143 -96 -1 -236 119 -257 Q149 -263 155 -229 C175 -98 138 75 29 132 L-70 135Z'),
    rim: path('M-161 -17 C-94 -161 42 -239 119 -257 Q148 -262 155 -226 C133 -255 93 -237 53 -201 L65 -218 Q5 -182 -21 -136 L-14 -160 Q-111 -80 -161 -17Z'),
    fold: path('M-112 -7 C-53 -142 93 -234 119 -223 C151 -210 157 -19 54 80Z'),
    pink: path('M-94 -14 C-40 -134 99 -223 116 -211 C139 -199 140 -28 50 65Z'),
    light: path('M-65 -30 Q-4 -152 110 -194 Q132 -108 70 38Z'),
    fluff: path('M-132 26 Q-133 -44 -72 -102 L-73 -71 Q-21 -130 60 -122 L26 -98 Q78 -99 112 -46 L78 -49 Q109 -26 102 37 Q72 60 27 74Z'),
    tuft: path('M-121 25 Q-118 -33 -84 -71 L-85 -42 Q-37 -105 26 -109 L-4 -86 Q46 -93 88 -57 L53 -60 Q92 -33 93 27 L32 62Z'),
    shadow: path('M-112 28 Q-81 -54 -16 -70 L-40 -42 Q-5 -56 33 -39 Q-9 -30 -29 -5 L4 -11 L-14 27Z'),
  };
  function drawEar(c: Context, far: boolean, angle: number) {
    c.save();
    c.translate(far ? 645 : 1193, far ? 365 : 351);
    c.rotate((angle * PI) / 180);
    if (far) c.scale(-0.9, 0.94);
    fill(c, ear.edge, ink);
    fill(c, ear.fur, gradient(c, 12, -257, 10, -15, '#92a1ff', hair, shade));
    fill(c, ear.rim, '#c6d5ff');
    fill(c, ear.fold, '#3c3b8b');
    fill(c, ear.pink, gradient(c, 82, -207, 62, -27, '#dc818d', '#ffb3ae'));
    fill(c, ear.light, '#ffc7bc');
    fill(c, ear.fluff, '#694c80');
    fill(c, ear.tuft, '#fff4e2');
    fill(c, ear.shadow, '#f0cecb');
    c.restore();
  }

  return function draw(
    c: Context,
    p: GlidePose,
    x: number,
    edge: number,
    scale: number,
    head?: HeadPlayback,
  ) {
    c.save();
    c.beginPath();
    c.rect(0, 0, c.canvas.width, edge);
    c.clip();
    c.translate(x, edge + p.y * scale);
    // 原稿朝左，右行时连双辫、高光和呆毛一起镜像，脚底和任务栏裁切线保持固定。
    c.scale(p.direction === 1 ? -scale : scale, scale);
    c.rotate(p.tilt);
    c.translate(-943, -921);
    c.imageSmoothingEnabled = true;
    c.imageSmoothingQuality = 'high';
    if (head?.style === 'cat') {
      const angles = head.sampleEars?.();
      drawEar(c, true, angles?.left ?? 0);
      drawEar(c, false, angles?.right ?? 0);
    }
    c.drawImage(core, 0, 0, 1536, 1000);
    drawEye(c, 0, p);
    drawEye(c, 1, p);
    cowlick(c, p);
    braidLeft(c, p.left);
    braidRight(c, p.right);
    c.restore();
  };
}
