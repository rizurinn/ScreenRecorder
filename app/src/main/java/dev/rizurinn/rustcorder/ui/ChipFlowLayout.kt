package dev.rizurinn.rustcorder.ui

import android.content.Context
import android.util.AttributeSet
import android.view.View
import android.view.ViewGroup

/**
 * Lays chips out in one even row when they all fit at their natural width,
 * and wraps them onto further lines when the font is too large for that.
 */
class ChipFlowLayout @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : ViewGroup(context, attrs) {

    private var evenRow = false

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val widthMode = MeasureSpec.getMode(widthMeasureSpec)
        val widthSize = MeasureSpec.getSize(widthMeasureSpec)
        val available = if (widthMode == MeasureSpec.UNSPECIFIED) Int.MAX_VALUE else widthSize - paddingLeft - paddingRight

        val children = (0 until childCount).map { getChildAt(it) }.filter { it.visibility != GONE }
        if (children.isEmpty()) {
            setMeasuredDimension(resolveSize(paddingLeft + paddingRight, widthMeasureSpec), resolveSize(paddingTop + paddingBottom, heightMeasureSpec))
            return
        }

        // Natural widths first, bounded by the row so a single chip never overflows.
        for (child in children) {
            val lp = child.layoutParams as MarginLayoutParams
            val widthSpec = getChildMeasureSpec(
                MeasureSpec.makeMeasureSpec(maxOf(0, available - lp.leftMargin - lp.rightMargin), MeasureSpec.AT_MOST),
                0,
                lp.width,
            )
            val heightSpec = getChildMeasureSpec(MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED), 0, lp.height)
            child.measure(widthSpec, heightSpec)
        }

        val natural = children.map { child ->
            val lp = child.layoutParams as MarginLayoutParams
            child.measuredWidth + lp.leftMargin + lp.rightMargin
        }
        val margins = children.sumOf { child ->
            val lp = child.layoutParams as MarginLayoutParams
            lp.leftMargin + lp.rightMargin
        }
        val share = if (available == Int.MAX_VALUE) 0 else (available - margins) / children.size
        evenRow = available != Int.MAX_VALUE && natural.sum() <= available && natural.all { it <= share }

        if (evenRow) {
            // Same look as before at normal font sizes: equal-width pills filling the row.
            val content = available - margins
            val base = content / children.size
            val extra = content % children.size
            var lineHeight = 0
            children.forEachIndexed { index, child ->
                val lp = child.layoutParams as MarginLayoutParams
                val widthSpec = MeasureSpec.makeMeasureSpec(base + if (index < extra) 1 else 0, MeasureSpec.EXACTLY)
                val heightSpec = getChildMeasureSpec(MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED), 0, lp.height)
                child.measure(widthSpec, heightSpec)
                lineHeight = maxOf(lineHeight, child.measuredHeight + lp.topMargin + lp.bottomMargin)
            }
            setMeasuredDimension(
                resolveSize(widthSize, widthMeasureSpec),
                resolveSize(lineHeight + paddingTop + paddingBottom, heightMeasureSpec),
            )
        } else {
            var lineWidth = 0
            var lineHeight = 0
            var totalHeight = 0
            var maxLineWidth = 0
            children.forEachIndexed { index, child ->
                val lp = child.layoutParams as MarginLayoutParams
                val w = natural[index]
                val h = child.measuredHeight + lp.topMargin + lp.bottomMargin
                if (lineWidth > 0 && lineWidth + w > available) {
                    totalHeight += lineHeight
                    maxLineWidth = maxOf(maxLineWidth, lineWidth)
                    lineWidth = 0
                    lineHeight = 0
                }
                lineWidth += w
                lineHeight = maxOf(lineHeight, h)
            }
            totalHeight += lineHeight
            maxLineWidth = maxOf(maxLineWidth, lineWidth)
            setMeasuredDimension(
                resolveSize(maxLineWidth + paddingLeft + paddingRight, widthMeasureSpec),
                resolveSize(totalHeight + paddingTop + paddingBottom, heightMeasureSpec),
            )
        }
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        val available = r - l - paddingLeft - paddingRight
        var x = paddingLeft
        var y = paddingTop
        var lineHeight = 0
        for (i in 0 until childCount) {
            val child = getChildAt(i)
            if (child.visibility == GONE) continue
            val lp = child.layoutParams as MarginLayoutParams
            val w = child.measuredWidth + lp.leftMargin + lp.rightMargin
            val h = child.measuredHeight + lp.topMargin + lp.bottomMargin
            if (!evenRow && x > paddingLeft && x + w > paddingLeft + available) {
                x = paddingLeft
                y += lineHeight
                lineHeight = 0
            }
            val left = x + lp.leftMargin
            val top = y + lp.topMargin
            child.layout(left, top, left + child.measuredWidth, top + child.measuredHeight)
            x += w
            lineHeight = maxOf(lineHeight, h)
        }
    }

    override fun generateDefaultLayoutParams(): LayoutParams =
        MarginLayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT)

    override fun generateLayoutParams(attrs: AttributeSet): LayoutParams = MarginLayoutParams(context, attrs)

    override fun checkLayoutParams(p: LayoutParams): Boolean = p is MarginLayoutParams
}
