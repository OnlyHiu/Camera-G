/* data/layout.js — 统一画框布局 + 可见区间计算（虚拟化）
 *
 * 所有画框比例一致（3:2），图片在框内自适应（object-fit: contain）。
 * 竖图不再改变画框宽度，而是左右留白。
 */

const GAP = 8;
const MONTH_H = 66;
const DAY_H = 40;
/** 画框宽高比，全部瓦片统一 */
export const FRAME_ASPECT = 3 / 2;

const MONTH_NAMES = ['一月', '二月', '三月', '四月', '五月', '六月', '七月', '八月', '九月', '十月', '十一月', '十二月'];

export function monthLabel(key) {
  const month = Number((key || '').slice(5, 7)) || 1;
  return MONTH_NAMES[Math.min(11, Math.max(0, month - 1))];
}

export function buildLayout(items, width, baseH) {
  const blocks = [];
  let top = 0;
  const push = (block, height) => {
    block.top = top;
    block.height = height;
    blocks.push(block);
    top += height;
  };

  let i = 0;
  while (i < items.length) {
    const key = (items[i].takenAt || '').slice(0, 7);
    const monthItems = [];
    while (i < items.length && (items[i].takenAt || '').slice(0, 7) === key) {
      monthItems.push(items[i]);
      i += 1;
    }

    const videos = monthItems.filter((a) => a.kind === 'video').length;
    push(
      {
        type: 'month',
        key,
        year: key.slice(0, 4),
        month: key.slice(5, 7),
        label: monthLabel(key),
        count: monthItems.length,
        videos,
      },
      MONTH_H
    );

    // 月份内部再按天分：每一天有自己的小标题和一批等高行
    let dayStart = 0;
    while (dayStart < monthItems.length) {
      const dayKey = (monthItems[dayStart].takenAt || '').slice(0, 10);
      const dayItems = [];
      while (
        dayStart < monthItems.length &&
        (monthItems[dayStart].takenAt || '').slice(0, 10) === dayKey
      ) {
        dayItems.push(monthItems[dayStart]);
        dayStart += 1;
      }

      push(
        {
          type: 'day',
          key: dayKey,
          day: dayKey.slice(8, 10),
          count: dayItems.length,
        },
        DAY_H
      );

      // 统一画框：列数由基准宽度决定，行内每格等宽等高
      const desiredWidth = Math.max(120, baseH * FRAME_ASPECT);
      const cols = Math.max(2, Math.min(8, Math.round((width + GAP) / (desiredWidth + GAP))));
      const tileWidth = (width - GAP * (cols - 1)) / cols;
      const tileHeight = tileWidth / FRAME_ASPECT;

      for (let start = 0; start < dayItems.length; start += cols) {
        const slice = dayItems.slice(start, start + cols);
        push(
          {
            type: 'row',
            items: slice.map((asset) => ({ asset, width: tileWidth })),
          },
          tileHeight + GAP
        );
      }
    }
  }

  return { blocks, total: top };
}

/** 二分找出可见块区间；overscan 以视口高度为单位 */
export function visibleRange(blocks, scrollTop, viewport, overscan = 1.0) {
  if (!blocks.length) return { start: 0, end: 0 };

  const from = Math.max(0, scrollTop - viewport * overscan);
  const to = scrollTop + viewport * (1 + overscan);

  let lo = 0;
  let hi = blocks.length - 1;
  let start = blocks.length;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (blocks[mid].top + blocks[mid].height >= from) {
      start = mid;
      hi = mid - 1;
    } else {
      lo = mid + 1;
    }
  }

  let end = start;
  while (end < blocks.length && blocks[end].top <= to) end += 1;

  return { start, end: Math.min(blocks.length, Math.max(end, start + 1)) };
}
