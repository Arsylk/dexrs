.class public Lfx/java/invoke/Invoke;
.super Ljava/lang/Object;
.source "Invoke.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/invoke/Invoke$Base;,
        Lfx/java/invoke/Invoke$Shape;,
        Lfx/java/invoke/Invoke$Derived;
    }
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static callDirect()I
    .registers 3

    .line 113
    new-instance v0, Lfx/java/invoke/Invoke$Base;

    invoke-direct {v0}, Lfx/java/invoke/Invoke$Base;-><init>()V

    .line 114
    new-instance v1, Lfx/java/invoke/Invoke$Base;

    const/4 v2, 0x5

    invoke-direct {v1, v2}, Lfx/java/invoke/Invoke$Base;-><init>(I)V

    .line 115
    invoke-virtual {v0}, Lfx/java/invoke/Invoke$Base;->callSecret()I

    move-result v0

    invoke-virtual {v1}, Lfx/java/invoke/Invoke$Base;->get()I

    move-result v1

    add-int/2addr v0, v1

    return v0
.end method

.method public static callInterface(Lfx/java/invoke/Invoke$Shape;)D
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 108
    invoke-interface {p0}, Lfx/java/invoke/Invoke$Shape;->area()D

    move-result-wide v0

    invoke-interface {p0}, Lfx/java/invoke/Invoke$Shape;->name()Ljava/lang/String;

    move-result-object p0

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    int-to-double v2, p0

    add-double/2addr v0, v2

    return-wide v0
.end method

.method public static callJoin()Ljava/lang/String;
    .registers 4

    const/4 v0, 0x1

    .line 170
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    const-wide/high16 v1, 0x4008000000000000L    # 3.0

    invoke-static {v1, v2}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v1

    const/4 v2, 0x0

    const-string v3, "two"

    filled-new-array {v0, v3, v1, v2}, [Ljava/lang/Object;

    move-result-object v0

    const-string v1, ","

    invoke-static {v1, v0}, Lfx/java/invoke/Invoke;->join(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static callRanges(Lfx/java/invoke/Invoke$Derived;Lfx/java/invoke/Invoke$Shape;Ljava/lang/Object;)I
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "d",
            "s",
            "o"
        }
    .end annotation

    const/4 v7, 0x4

    .line 138
    const-string v8, "five"

    const/4 v1, 0x1

    const-wide/16 v2, 0x2

    const-wide/high16 v5, 0x4008000000000000L    # 3.0

    move-object v0, p0

    move-object v4, p2

    invoke-virtual/range {v0 .. v8}, Lfx/java/invoke/Invoke$Derived;->many(IJLjava/lang/Object;DILjava/lang/String;)I

    move-result p0

    .line 139
    const-string v8, "five"

    move-object v0, p1

    invoke-interface/range {v0 .. v8}, Lfx/java/invoke/Invoke$Shape;->combine(IJLjava/lang/Object;DILjava/lang/String;)I

    move-result p1

    .line 140
    new-instance v0, Lfx/java/invoke/Invoke$Derived;

    const-string v8, "five"

    invoke-direct/range {v0 .. v8}, Lfx/java/invoke/Invoke$Derived;-><init>(IJLjava/lang/Object;DILjava/lang/String;)V

    add-int/2addr p0, p1

    .line 141
    invoke-virtual {v0}, Lfx/java/invoke/Invoke$Derived;->get()I

    move-result p1

    add-int/2addr p0, p1

    return p0
.end method

.method public static callStatic(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 98
    invoke-static {p0}, Lfx/java/invoke/Invoke$Base;->twice(I)I

    move-result v0

    invoke-static {p0}, Ljava/lang/Math;->abs(I)I

    move-result p0

    add-int/2addr v0, p0

    return v0
.end method

.method public static callStaticRange(I)I
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    add-int/lit8 v1, p0, 0x1

    add-int/lit8 v2, p0, 0x2

    add-int/lit8 v3, p0, 0x3

    add-int/lit8 v4, p0, 0x4

    add-int/lit8 v5, p0, 0x5

    move v0, p0

    .line 124
    invoke-static/range {v0 .. v5}, Lfx/java/invoke/Invoke;->sixArgs(IIIIII)I

    move-result p0

    return p0
.end method

.method public static callVarargs([I)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "arr"
        }
    .end annotation

    const/4 v0, 0x0

    .line 154
    new-array v0, v0, [I

    invoke-static {v0}, Lfx/java/invoke/Invoke;->sum([I)I

    move-result v0

    const/4 v1, 0x1

    filled-new-array {v1}, [I

    move-result-object v2

    invoke-static {v2}, Lfx/java/invoke/Invoke;->sum([I)I

    move-result v2

    add-int/2addr v0, v2

    const/4 v2, 0x2

    const/4 v3, 0x3

    filled-new-array {v1, v2, v3}, [I

    move-result-object v1

    invoke-static {v1}, Lfx/java/invoke/Invoke;->sum([I)I

    move-result v1

    add-int/2addr v0, v1

    invoke-static {p0}, Lfx/java/invoke/Invoke;->sum([I)I

    move-result p0

    add-int/2addr v0, p0

    return v0
.end method

.method public static callVirtual(Lfx/java/invoke/Invoke$Base;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "b"
        }
    .end annotation

    .line 103
    invoke-virtual {p0}, Lfx/java/invoke/Invoke$Base;->get()I

    move-result v0

    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I

    move-result p0

    add-int/2addr v0, p0

    return v0
.end method

.method public static callWideMix(ILjava/lang/Object;)J
    .registers 13
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "o"
        }
    .end annotation

    int-to-long v0, p0

    const-wide/16 v2, 0x2

    mul-long v5, v0, v2

    int-to-double v0, p0

    const-wide/high16 v2, 0x3fe0000000000000L    # 0.5

    mul-double v7, v0, v2

    move v10, p0

    move v4, p0

    move-object v9, p1

    .line 133
    invoke-static/range {v4 .. v10}, Lfx/java/invoke/Invoke;->wideMix(IJDLjava/lang/Object;I)J

    move-result-wide p0

    return-wide p0
.end method

.method public static chain(Ljava/lang/StringBuilder;)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "sb"
        }
    .end annotation

    const/4 v0, 0x1

    .line 175
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v0, "x"

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-wide/16 v0, 0x2

    invoke-virtual {p0, v0, v1}, Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->reverse()Ljava/lang/StringBuilder;

    move-result-object p0

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static factorial(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x1

    if-gt p0, v0, :cond_0

    return v0

    :cond_0
    add-int/lit8 v0, p0, -0x1

    .line 209
    invoke-static {v0}, Lfx/java/invoke/Invoke;->factorial(I)I

    move-result v0

    mul-int/2addr p0, v0

    return p0
.end method

.method public static ignoreResults(Lfx/java/invoke/Invoke$Base;Lfx/java/invoke/Invoke$Shape;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "b",
            "s"
        }
    .end annotation

    .line 190
    invoke-virtual {p0}, Lfx/java/invoke/Invoke$Base;->get()I

    .line 191
    invoke-interface {p1}, Lfx/java/invoke/Invoke$Shape;->area()D

    const/4 p0, 0x3

    .line 192
    invoke-static {p0}, Lfx/java/invoke/Invoke$Base;->twice(I)I

    .line 193
    new-instance p0, Lfx/java/invoke/Invoke$Base;

    const/4 p1, 0x2

    invoke-direct {p0, p1}, Lfx/java/invoke/Invoke$Base;-><init>(I)V

    return-void
.end method

.method public static varargs join(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "sep",
            "parts"
        }
    .end annotation

    .line 159
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 160
    array-length v1, p1

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v1, :cond_1

    aget-object v3, p1, v2

    .line 161
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->length()I

    move-result v4

    if-lez v4, :cond_0

    .line 162
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 164
    :cond_0
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 166
    :cond_1
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static names(Lfx/java/invoke/Invoke$Derived;Lfx/java/invoke/Invoke$Shape;)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "d",
            "s"
        }
    .end annotation

    .line 214
    invoke-virtual {p0}, Lfx/java/invoke/Invoke$Derived;->name()Ljava/lang/String;

    move-result-object p0

    invoke-interface {p1}, Lfx/java/invoke/Invoke$Shape;->name()Ljava/lang/String;

    move-result-object p1

    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static objectMethods(Ljava/lang/Object;Ljava/lang/Object;)Z
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 180
    invoke-virtual {p0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I

    move-result v0

    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I

    move-result v1

    if-ne v0, v1, :cond_0

    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object p0

    invoke-virtual {p1}, Ljava/lang/Object;->toString()Ljava/lang/String;

    move-result-object p1

    invoke-virtual {p0, p1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static polymorphic(Z)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "derived"
        }
    .end annotation

    const/4 v0, 0x2

    if-eqz p0, :cond_0

    .line 198
    new-instance p0, Lfx/java/invoke/Invoke$Derived;

    invoke-direct {p0, v0}, Lfx/java/invoke/Invoke$Derived;-><init>(I)V

    goto :goto_0

    :cond_0
    new-instance p0, Lfx/java/invoke/Invoke$Base;

    invoke-direct {p0, v0}, Lfx/java/invoke/Invoke$Base;-><init>(I)V

    .line 199
    :goto_0
    invoke-virtual {p0}, Lfx/java/invoke/Invoke$Base;->get()I

    move-result p0

    return p0
.end method

.method public static sixArgs(IIIIII)I
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e",
            "f"
        }
    .end annotation

    add-int/2addr p0, p1

    add-int/2addr p0, p2

    add-int/2addr p0, p3

    add-int/2addr p0, p4

    add-int/2addr p0, p5

    return p0
.end method

.method public static staticViaInstance(Lfx/java/invoke/Invoke$Base;)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "b"
        }
    .end annotation

    const/4 p0, 0x4

    .line 204
    invoke-static {p0}, Lfx/java/invoke/Invoke$Base;->twice(I)I

    move-result p0

    return p0
.end method

.method public static varargs sum([I)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .line 147
    array-length v0, p0

    const/4 v1, 0x0

    move v2, v1

    :goto_0
    if-ge v1, v0, :cond_0

    aget v3, p0, v1

    add-int/2addr v2, v3

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_0
    return v2
.end method

.method public static wideMix(IJDLjava/lang/Object;I)J
    .registers 9
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "a",
            "b",
            "c",
            "d",
            "e"
        }
    .end annotation

    int-to-long v0, p0

    add-long/2addr v0, p1

    double-to-long p0, p3

    add-long/2addr v0, p0

    if-nez p5, :cond_0

    const/4 p0, 0x0

    goto :goto_0

    :cond_0
    const/4 p0, 0x1

    :goto_0
    int-to-long p0, p0

    add-long/2addr v0, p0

    int-to-long p0, p6

    add-long/2addr v0, p0

    return-wide v0
.end method

.method public static wideReturn(J)J
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 185
    invoke-static {p0, p1}, Ljava/lang/Long;->highestOneBit(J)J

    move-result-wide v0

    const-wide/16 v2, 0x1

    invoke-static {p0, p1, v2, v3}, Ljava/lang/Math;->max(JJ)J

    move-result-wide p0

    add-long/2addr v0, p0

    return-wide v0
.end method
