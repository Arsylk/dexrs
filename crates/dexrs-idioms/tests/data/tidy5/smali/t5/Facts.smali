.class public Lt5/Facts;
.super Ljava/lang/Object;
.source "Facts.java"

# Shapes of the tidy passes of plugin run P5 (docs/DECOMPILE.md §8.1): integral facts, unused
# pure expressions, redundant casts and the box-unbox pair, and legalise's catch over a bare
# `throw null`. Hand-written, modelled on AliCrackme_1's k2015.a1.Check.

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# if (i % 1 != 0) return -1; return i + 1;  (the dead branch goes)
.method public static remOne(I)I
    .registers 2
    rem-int/lit8 v0, p0, 0x1
    if-eqz v0, :keep
    const/4 v0, -0x1
    return v0
    :keep
    add-int/lit8 v0, p0, 0x1
    return v0
.end method

# return j % -1L + j;  (a long remainder by -1 is 0L)
.method public static remLong(J)J
    .registers 6
    const-wide/16 v0, -0x1
    rem-long v2, p0, v0
    add-long/2addr v2, p0
    return-wide v2
.end method

# if ((s.hashCode() & 0xF) < 0) return 1; return 2;  (the call stays: s may be null)
.method public static maskHash(Ljava/lang/String;)I
    .registers 2
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    move-result v0
    and-int/lit8 v0, v0, 0xf
    if-gez v0, :pos
    const/4 v0, 0x1
    return v0
    :pos
    const/4 v0, 0x2
    return v0
.end method

# if ((j & 0xFFL) < 0L) return 8; return 7;
.method public static maskLong(J)I
    .registers 6
    const-wide/16 v0, 0xff
    and-long v0, p0, v0
    const-wide/16 v2, 0x0
    cmp-long v0, v0, v2
    if-ltz v0, :neg
    const/4 v0, 0x7
    return v0
    :neg
    const/16 v0, 0x8
    return v0
.end method

# return ((i & 7) < 0 ? 8 : 7) + i;
.method public static maskTernary(I)I
    .registers 3
    and-int/lit8 v0, p0, 0x7
    if-ltz v0, :neg
    const/4 v1, 0x7
    goto :done
    :neg
    const/16 v1, 0x8
    :done
    add-int/2addr v1, p0
    return v1
.end method

# if (f % 1.0f != 0.0f) return 1; return 0;  (a floating remainder stays)
.method public static floatRem(F)I
    .registers 3
    const/high16 v0, 0x3f800000
    rem-float v0, p0, v0
    const/4 v1, 0x0
    cmpl-float v0, v0, v1
    if-eqz v0, :zero
    const/4 v0, 0x1
    return v0
    :zero
    const/4 v0, 0x0
    return v0
.end method

# if ((i & -16) < 0) return 1; return 0;  (a negative mask stays)
.method public static negMask(I)I
    .registers 2
    and-int/lit8 v0, p0, -0x10
    if-gez v0, :pos
    const/4 v0, 0x1
    return v0
    :pos
    const/4 v0, 0x0
    return v0
.end method

# if ((arr[0] & 0xF) < 0) return 1; return 0;  (the read may throw and has no statement form)
.method public static arrayMask([I)I
    .registers 3
    const/4 v0, 0x0
    aget v0, p0, v0
    and-int/lit8 v0, v0, 0xf
    if-gez v0, :pos
    const/4 v0, 0x1
    return v0
    :pos
    const/4 v0, 0x0
    return v0
.end method

# Boolean.valueOf("4680".equals(s)).booleanValue(); s.hashCode(); Integer.valueOf(s.length());
# System.nanoTime(); return s.length();
.method public static unused(Ljava/lang/String;)I
    .registers 3
    const-string v0, "4680"
    invoke-virtual {v0, p0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z
    move-result v0
    invoke-static {v0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Boolean;->booleanValue()Z
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v1
    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    invoke-static {}, Ljava/lang/System;->nanoTime()J
    invoke-virtual {p0}, Ljava/lang/String;->length()I
    move-result v1
    return v1
.end method

# return (long) Integer.valueOf(Integer.parseInt(s)).intValue();
.method public static boxPair(Ljava/lang/String;)J
    .registers 3
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I
    move-result v0
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I
    move-result v0
    int-to-long v0, v0
    return-wide v0
.end method

# return ((Integer) (Object) String.valueOf(i)).intValue();  (a cast to another type stays)
.method public static wrongCast(I)I
    .registers 2
    invoke-static {p0}, Ljava/lang/String;->valueOf(I)Ljava/lang/String;
    move-result-object v0
    check-cast v0, Ljava/lang/Integer;
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I
    move-result v0
    return v0
.end method

# try { if (i > 0) throw null; } catch (IOException e) { return 1; } return 2;
.method public static nullCatch(I)I
    .registers 2
    :try_start_0
    if-lez p0, :skip
    const/4 v0, 0x0
    throw v0
    :skip
    const/4 v0, 0x2
    :try_end_0
    .catch Ljava/io/IOException; {:try_start_0 .. :try_end_0} :handler
    return v0
    :handler
    move-exception v0
    const/4 v0, 0x1
    return v0
.end method

# try { if (i > 0) throw null; } catch (IOException | IllegalStateException e) { return 1; }
# return 2;
.method public static nullMulti(I)I
    .registers 2
    :try_start_0
    if-lez p0, :skip
    const/4 v0, 0x0
    throw v0
    :skip
    const/4 v0, 0x2
    :try_end_0
    .catch Ljava/io/IOException; {:try_start_0 .. :try_end_0} :handler
    .catch Ljava/lang/IllegalStateException; {:try_start_0 .. :try_end_0} :handler
    return v0
    :handler
    move-exception v0
    const/4 v0, 0x1
    return v0
.end method
