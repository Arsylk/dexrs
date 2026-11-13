.class public Ltf/Shapes;
.super Ljava/lang/Object;
.source "Shapes.java"

# Hand-written shapes of the control-flow tidy passes (docs/DECOMPILE.md §8.1), modelled on
# the labeled blocks, loops and copies R8 and d8 leave in com.hddoc.hink. tests/tidy_flow.rs
# exports them with tidy on and off, compiles both and runs one against the other.

.field static sink:I

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static ratio(F)F
    .registers 2
    const/high16 v0, 0x40000000    # 2.0f
    div-float v0, p0, v0
    return v0
.end method

.method public static next(I)I
    .registers 3
    sget v0, Ltf/Shapes;->sink:I
    add-int/2addr v0, p0
    sput v0, Ltf/Shapes;->sink:I
    const/16 v1, 0x64
    if-le v0, v1, :ok
    new-instance v1, Ljava/lang/IllegalStateException;
    invoke-direct {v1}, Ljava/lang/IllegalStateException;-><init>()V
    throw v1
    :ok
    return v0
.end method

# (a)+(b): L: { if (ratio(f) != 1.0f) { if (!g) { r = 1; break L; } } r = 2; } return r;
.method public static tailOne(FZ)I
    .registers 4
    invoke-static {p0}, Ltf/Shapes;->ratio(F)F
    move-result v0
    const/high16 v1, 0x3f800000    # 1.0f
    cmpl-float v0, v0, v1
    if-nez v0, :cond_0
    goto :goto_0
    :cond_0
    if-eqz p1, :cond_1
    :goto_0
    const/4 v0, 0x2
    goto :goto_1
    :cond_1
    const/4 v0, 0x1
    :goto_1
    return v0
.end method

# L: { if (i != 90) { if (i != 270) { z = false; break L; } } z = true; } return z;
.method public static rightAngle(I)Z
    .registers 3
    const/16 v0, 0x5a
    if-eq p0, v0, :yes
    const/16 v0, 0x10e
    if-eq p0, v0, :yes
    const/4 v1, 0x0
    goto :done
    :yes
    const/4 v1, 0x1
    :done
    return v1
.end method

# (c): L: { if (a > 0) { sink++; if (b > 0) { r = a; break L; } } r = b; } return r * 3;
# The one-statement tail is copied to both fall-through points.
.method public static copiedTail(II)I
    .registers 4
    if-lez p0, :tail
    sget v0, Ltf/Shapes;->sink:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltf/Shapes;->sink:I
    if-lez p1, :tail
    move v1, p0
    goto :done
    :tail
    move v1, p1
    :done
    mul-int/lit8 v1, v1, 0x3
    return v1
.end method

# A tail of four statements is not copied: the label stays.
.method public static longTail(II)I
    .registers 4
    if-lez p0, :tail
    sget v0, Ltf/Shapes;->sink:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Ltf/Shapes;->sink:I
    if-lez p1, :tail
    move v1, p0
    goto :done
    :tail
    invoke-static {p1}, Ltf/Shapes;->next(I)I
    move-result v1
    sput v1, Ltf/Shapes;->sink:I
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    move-result v1
    sput v1, Ltf/Shapes;->sink:I
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    move-result v1
    :done
    return v1
.end method

# A tail that calls is not moved into the try whose handler would catch what it throws.
.method public static tailAfterTry(I)I
    .registers 4
    :try_start
    invoke-static {p0}, Ltf/Shapes;->next(I)I
    move-result v0
    if-gtz v0, :skip
    invoke-static {v0}, Ltf/Shapes;->next(I)I
    move-result v0
    :try_end
    .catch Ljava/lang/IllegalStateException; {:try_start .. :try_end} :handler
    invoke-static {v0}, Ltf/Shapes;->next(I)I
    move-result v0
    :skip
    return v0
    :handler
    move-exception v1
    const/4 v0, -0x1
    goto :skip
.end method

# A loop whose break leaves past the code after it: the code moves before the loop's own
# exit. L: { while (true) { if (i < 0) break L; if (p(i)) break; i--; } r = i * 2; } r += 1;
.method public static loopExit(I)I
    .registers 3
    :head
    if-ltz p0, :after
    invoke-static {p0}, Ltf/Shapes;->next(I)I
    move-result v0
    rem-int/lit8 v0, v0, 0x7
    if-eqz v0, :found
    add-int/lit8 p0, p0, -0x1
    goto :head
    :found
    mul-int/lit8 p0, p0, 0x2
    :after
    add-int/lit8 p0, p0, 0x1
    return p0
.end method

# while (true) with a trailing test and a continue: no do-while.
.method public static trailingWithContinue(I)I
    .registers 4
    const/4 v0, 0x0
    const/4 v1, 0x0
    :head
    add-int/lit8 v0, v0, 0x1
    rem-int/lit8 v2, v0, 0x3
    if-eqz v2, :head
    add-int/2addr v1, v0
    if-le v1, p0, :head
    return v1
.end method

# while (true) with a trailing test and no continue: a do-while.
.method public static trailingTest(I)I
    .registers 3
    const/4 v0, 0x0
    :head
    add-int/2addr v0, p0
    add-int/lit8 p0, p0, -0x1
    if-gtz p0, :head
    return v0
.end method

# A variable read by the handler, copied before each call inside the try (the copies of the
# exception edges, docs/STRUCTURE.md §2 step 6): x = y repeats while both hold one value.
.method public static copies(I)I
    .registers 4
    const/4 v0, 0x0
    :try_start
    invoke-static {p0}, Ltf/Shapes;->next(I)I
    move-result v1
    move v0, v1
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    const/4 v0, 0x5
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    move-result v1
    :try_end
    .catch Ljava/lang/IllegalStateException; {:try_start .. :try_end} :handler
    add-int/2addr v1, v0
    return v1
    :handler
    move-exception v2
    return v0
.end method

# if (c) { int x = ..; .. } else { throw } int x = ..: the guard would put two locals named
# x in one scope; it stays.
.method public static guardNames(I)I
    .registers 5
    if-ltz p0, :bad
    add-int/lit8 v0, p0, 0x1
    .local v0, "x":I
    invoke-static {v0}, Ltf/Shapes;->next(I)I
    move-result v1
    sput v1, Ltf/Shapes;->sink:I
    invoke-static {v1}, Ltf/Shapes;->next(I)I
    .end local v0
    int-to-long v2, p0
    .local v2, "x":J
    long-to-int v1, v2
    return v1
    :bad
    new-instance v1, Ljava/lang/IllegalArgumentException;
    invoke-direct {v1}, Ljava/lang/IllegalArgumentException;-><init>()V
    throw v1
.end method

# if (c) { ..; return v; } else { B }: else-after-return.
.method public static elseAfterReturn(I)I
    .registers 3
    if-nez p0, :other
    const/4 v0, -0x1
    return v0
    :other
    invoke-static {p0}, Ltf/Shapes;->next(I)I
    move-result v0
    add-int/2addr v0, p0
    return v0
.end method

# if (c) { return true; } return false; over a boxed Boolean: unboxing stays visible.
.method public static boxed(Ljava/lang/Boolean;)Z
    .registers 2
    invoke-virtual {p0}, Ljava/lang/Boolean;->booleanValue()Z
    move-result v0
    if-eqz v0, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method

# A tail after a try that unboxes (int x = num, an implicit intValue()) is not moved into the
# try: its handler would catch the NullPointerException of a null num.
# L: { try { r = next(a); if (r > 0) break L; r = next(r); } catch (RuntimeException e) {
# return -1; } int x = num; r += x * x; } return r;
.method public static unboxDecl(Ljava/lang/Integer;I)I
    .registers 4
    :try_start
    invoke-static {p1}, Ltf/Shapes;->next(I)I
    move-result v0
    if-gtz v0, :skip
    invoke-static {v0}, Ltf/Shapes;->next(I)I
    move-result v0
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    invoke-virtual {p0}, Ljava/lang/Integer;->intValue()I
    move-result v1
    mul-int v1, v1, v1
    add-int/2addr v0, v1
    :skip
    return v0
    :handler
    move-exception v1
    const/4 v0, -0x1
    return v0
.end method

# The same with a conditional over a Boolean: r += flag ? 3 : 5 unboxes flag.
.method public static unboxCond(Ljava/lang/Boolean;I)I
    .registers 4
    :try_start
    invoke-static {p1}, Ltf/Shapes;->next(I)I
    move-result v0
    if-gtz v0, :skip
    invoke-static {v0}, Ltf/Shapes;->next(I)I
    move-result v0
    :try_end
    .catch Ljava/lang/RuntimeException; {:try_start .. :try_end} :handler
    invoke-virtual {p0}, Ljava/lang/Boolean;->booleanValue()Z
    move-result v1
    if-nez v1, :three
    const/4 v1, 0x5
    goto :add
    :three
    const/4 v1, 0x3
    :add
    add-int/2addr v0, v1
    :skip
    return v0
    :handler
    move-exception v1
    const/4 v0, -0x1
    return v0
.end method
