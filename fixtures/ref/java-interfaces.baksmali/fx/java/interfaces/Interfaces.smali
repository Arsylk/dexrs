.class public Lfx/java/interfaces/Interfaces;
.super Ljava/lang/Object;
.source "Interfaces.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/interfaces/Interfaces$Shape;,
        Lfx/java/interfaces/Interfaces$Plus;,
        Lfx/java/interfaces/Interfaces$IntOp;,
        Lfx/java/interfaces/Interfaces$Marker;,
        Lfx/java/interfaces/Interfaces$Outer;,
        Lfx/java/interfaces/Interfaces$Square;,
        Lfx/java/interfaces/Interfaces$Tri;,
        Lfx/java/interfaces/Interfaces$Source;,
        Lfx/java/interfaces/Interfaces$Poly;,
        Lfx/java/interfaces/Interfaces$Named;
    }
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static isMarker(Ljava/lang/Object;)Z
    .registers 2
    .param p0, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 163
    instance-of v0, p0, Lfx/java/interfaces/Interfaces$Marker;

    if-eqz v0, :cond_0

    instance-of v0, p0, Lfx/java/interfaces/Interfaces$Outer$Inner;

    if-nez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static useAll()I
    .registers 4

    .line 167
    const/4 v0, 0x3

    new-array v0, v0, [Lfx/java/interfaces/Interfaces$Shape;

    new-instance v1, Lfx/java/interfaces/Interfaces$Square;

    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    invoke-direct {v1, v2, v3}, Lfx/java/interfaces/Interfaces$Square;-><init>(D)V

    const/4 v2, 0x0

    aput-object v1, v0, v2

    new-instance v1, Lfx/java/interfaces/Interfaces$Tri;

    invoke-direct {v1}, Lfx/java/interfaces/Interfaces$Tri;-><init>()V

    const/4 v2, 0x1

    aput-object v1, v0, v2

    const/4 v1, 0x2

    invoke-static {}, Lfx/java/interfaces/Interfaces$Shape;->unit()Lfx/java/interfaces/Interfaces$Shape;

    move-result-object v2

    aput-object v2, v0, v1

    invoke-static {v0}, Lfx/java/interfaces/Interfaces;->useShapes([Lfx/java/interfaces/Interfaces$Shape;)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    invoke-static {}, Lfx/java/interfaces/Interfaces;->useStatics()Ljava/lang/String;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v1

    add-int/2addr v0, v1

    new-instance v1, Lfx/java/interfaces/Interfaces$Plus;

    invoke-direct {v1}, Lfx/java/interfaces/Interfaces$Plus;-><init>()V

    invoke-static {v1}, Lfx/java/interfaces/Interfaces;->useOps(Lfx/java/interfaces/Interfaces$IntOp;)I

    move-result v1

    add-int/2addr v0, v1

    .line 168
    new-instance v1, Lfx/java/interfaces/Interfaces$Plus;

    invoke-direct {v1}, Lfx/java/interfaces/Interfaces$Plus;-><init>()V

    invoke-static {v1}, Lfx/java/interfaces/Interfaces;->isMarker(Ljava/lang/Object;)Z

    move-result v1

    add-int/2addr v0, v1

    new-instance v1, Lfx/java/interfaces/Interfaces$Outer$Impl;

    invoke-direct {v1}, Lfx/java/interfaces/Interfaces$Outer$Impl;-><init>()V

    instance-of v1, v1, Lfx/java/interfaces/Interfaces$Outer;

    add-int/2addr v0, v1

    .line 167
    return v0
.end method

.method public static useOps(Lfx/java/interfaces/Interfaces$IntOp;)I
    .registers 5
    .param p0, "op"    # Lfx/java/interfaces/Interfaces$IntOp;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "op"
        }
    .end annotation

    .line 159
    new-instance v0, Lfx/java/interfaces/Interfaces$Plus;

    invoke-direct {v0}, Lfx/java/interfaces/Interfaces$Plus;-><init>()V

    invoke-interface {p0, v0}, Lfx/java/interfaces/Interfaces$IntOp;->andThen(Lfx/java/interfaces/Interfaces$IntOp;)Lfx/java/interfaces/Interfaces$IntOp;

    move-result-object v0

    const/4 v1, 0x1

    const/4 v2, 0x2

    invoke-interface {v0, v1, v2}, Lfx/java/interfaces/Interfaces$IntOp;->apply(II)I

    move-result v0

    new-instance v1, Lfx/java/interfaces/Interfaces$Plus;

    invoke-direct {v1}, Lfx/java/interfaces/Interfaces$Plus;-><init>()V

    invoke-virtual {v1, p0}, Lfx/java/interfaces/Interfaces$Plus;->andThen(Lfx/java/interfaces/Interfaces$IntOp;)Lfx/java/interfaces/Interfaces$IntOp;

    move-result-object v1

    const/4 v2, 0x3

    const/4 v3, 0x4

    invoke-interface {v1, v2, v3}, Lfx/java/interfaces/Interfaces$IntOp;->apply(II)I

    move-result v1

    add-int/2addr v0, v1

    return v0
.end method

.method public static varargs useShapes([Lfx/java/interfaces/Interfaces$Shape;)Ljava/lang/String;
    .registers 8
    .param p0, "shapes"    # [Lfx/java/interfaces/Interfaces$Shape;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "shapes"
        }
    .end annotation

    .line 146
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 147
    .local v0, "sb":Ljava/lang/StringBuilder;
    array-length v1, p0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v1, :cond_0

    aget-object v3, p0, v2

    .line 148
    .local v3, "s":Lfx/java/interfaces/Interfaces$Shape;
    invoke-interface {v3}, Lfx/java/interfaces/Interfaces$Shape;->describe()Ljava/lang/String;

    move-result-object v4

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-interface {v3}, Lfx/java/interfaces/Interfaces$Shape;->tagged()Ljava/lang/String;

    move-result-object v5

    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-interface {v3}, Lfx/java/interfaces/Interfaces$Shape;->area()D

    move-result-wide v5

    invoke-virtual {v4, v5, v6}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    .line 147
    .end local v3    # "s":Lfx/java/interfaces/Interfaces$Shape;
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 150
    :cond_0
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1
.end method

.method public static useStatics()Ljava/lang/String;
    .registers 4

    .line 155
    invoke-static {}, Lfx/java/interfaces/Interfaces$Shape;->unit()Lfx/java/interfaces/Interfaces$Shape;

    move-result-object v0

    invoke-interface {v0}, Lfx/java/interfaces/Interfaces$Shape;->describe()Ljava/lang/String;

    move-result-object v0

    const-wide/high16 v1, 0x3ff0000000000000L    # 1.0

    invoke-static {v1, v2}, Lfx/java/interfaces/Interfaces$Shape;->fmt(D)Ljava/lang/String;

    move-result-object v1

    invoke-static {}, Lfx/java/interfaces/Interfaces$Shape;->countSides()I

    move-result v2

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v3, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "shape0"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
