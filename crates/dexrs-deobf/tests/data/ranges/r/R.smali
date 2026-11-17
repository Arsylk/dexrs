.class public final Lr/R;
.super Ljava/lang/Object;
.source "R.java"

# DEOBF §11.1: a device-range getter inside an evaluated body stops the evaluation.
.method public static slop()I
    .registers 1
    invoke-static {}, Landroid/view/ViewConfiguration;->getTouchSlop()I
    move-result v0
    shr-int/lit8 v0, v0, 0x8
    return v0
.end method

.method public static clock()J
    .registers 2
    invoke-static {}, Landroid/os/SystemClock;->uptimeMillis()J
    move-result-wide v0
    return-wide v0
.end method

.method public static prio(I)I
    .registers 1
    invoke-static {p0}, Landroid/os/Process;->getThreadPriority(I)I
    move-result p0
    return p0
.end method

# The getter named through a program subclass resolves to the framework's.
.method public static viaSub()I
    .registers 1
    invoke-static {}, Lr/Vc;->getTouchSlop()I
    move-result v0
    return v0
.end method

# A program subclass declaring its own static getTouchSlop: not a device range.
.method public static own()I
    .registers 1
    invoke-static {}, Lr/Vc2;->getTouchSlop()I
    move-result v0
    return v0
.end method

# DEOBF §10.2: Class.forName("android.graphics.Color").getMethod("rgb", int, int, int)
# .invoke(null, 0, 0, 0) folds through §8.1 and the exact port of Color.rgb.
.method public static reflRgb()I
    .registers 6
    const-string v0, "android.graphics.Color"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    const-string v1, "rgb"
    const/4 v2, 0x3
    new-array v2, v2, [Ljava/lang/Class;
    sget-object v3, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    const/4 v4, 0x0
    aput-object v3, v2, v4
    const/4 v4, 0x1
    aput-object v3, v2, v4
    const/4 v4, 0x2
    aput-object v3, v2, v4
    invoke-virtual {v0, v1, v2}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    const/4 v1, 0x3
    new-array v1, v1, [Ljava/lang/Object;
    const/4 v2, 0x0
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v3
    aput-object v3, v1, v2
    const/4 v2, 0x1
    aput-object v3, v1, v2
    const/4 v2, 0x2
    aput-object v3, v1, v2
    const/4 v2, 0x0
    invoke-virtual {v0, v2, v1}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/Integer;
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I
    move-result v0
    return v0
.end method

# The same chain into a device-range getter does not fold (§10.2: ranges only at a root call).
.method public static reflClock()J
    .registers 4
    const-string v0, "android.os.SystemClock"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    const-string v1, "uptimeMillis"
    const/4 v2, 0x0
    new-array v3, v2, [Ljava/lang/Class;
    invoke-virtual {v0, v1, v3}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    new-array v3, v2, [Ljava/lang/Object;
    const/4 v1, 0x0
    invoke-virtual {v0, v1, v3}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/Long;
    invoke-virtual {v0}, Ljava/lang/Long;->longValue()J
    move-result-wide v0
    return-wide v0
.end method

# DEOBF §10.2 and §3.2: cmp-long, cmpl and cmpg over float and double.
.method public static cmpL(JJ)I
    .registers 5
    cmp-long v0, p0, p2
    return v0
.end method

.method public static cmplF(FF)I
    .registers 3
    cmpl-float v0, p0, p1
    return v0
.end method

.method public static cmpgF(FF)I
    .registers 3
    cmpg-float v0, p0, p1
    return v0
.end method

.method public static cmplD(DD)I
    .registers 5
    cmpl-double v0, p0, p2
    return v0
.end method

.method public static cmpgD(DD)I
    .registers 5
    cmpg-double v0, p0, p2
    return v0
.end method

# A call-site argument hidden behind framework queries (Guarded.use1's shape without the
# range): (char) (TextUtils.getTrimmedLength("") + 41397) and Color.blue(0) evaluate exactly.
.method public static hidden()I
    .registers 3
    const-string v0, ""
    invoke-static {v0}, Landroid/text/TextUtils;->getTrimmedLength(Ljava/lang/CharSequence;)I
    move-result v0
    const v1, 0xa1b5
    add-int/2addr v0, v1
    int-to-char v0, v0
    const/4 v1, 0x0
    invoke-static {v1}, Landroid/graphics/Color;->blue(I)I
    move-result v1
    add-int/2addr v0, v1
    return v0
.end method
