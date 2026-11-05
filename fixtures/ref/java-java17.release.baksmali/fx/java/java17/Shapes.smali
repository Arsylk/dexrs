.class public final Lfx/java/java17/Shapes;
.super Ljava/lang/Object;
.source "Shapes.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/java17/Shapes$Circle;,
        Lfx/java/java17/Shapes$Square;,
        Lfx/java/java17/Shapes$Triangle;,
        Lfx/java/java17/Shapes$Quad;,
        Lfx/java/java17/Shapes$Kite;,
        Lfx/java/java17/Shapes$Shape;,
        Lfx/java/java17/Shapes$Poly;
    }
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static area(IDD)D
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "kind",
            "a",
            "b"
        }
    .end annotation

    .line 134
    invoke-static {p0, p1, p2, p3, p4}, Lfx/java/java17/Shapes;->make(IDD)Lfx/java/java17/Shapes$Shape;

    move-result-object p0

    invoke-interface {p0}, Lfx/java/java17/Shapes$Shape;->area()D

    move-result-wide p0

    return-wide p0
.end method

.method public static describe(Lfx/java/java17/Shapes$Shape;)Ljava/lang/String;
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 139
    instance-of v0, p0, Lfx/java/java17/Shapes$Circle;

    if-eqz v0, :cond_0

    check-cast p0, Lfx/java/java17/Shapes$Circle;

    .line 140
    invoke-virtual {p0}, Lfx/java/java17/Shapes$Circle;->r()D

    move-result-wide v0

    new-instance p0, Ljava/lang/StringBuilder;

    const-string v2, "circle r="

    invoke-direct {p0, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {p0, v0, v1}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 141
    :cond_0
    instance-of v0, p0, Lfx/java/java17/Shapes$Square;

    if-eqz v0, :cond_1

    check-cast p0, Lfx/java/java17/Shapes$Square;

    .line 142
    invoke-virtual {p0}, Lfx/java/java17/Shapes$Square;->side()D

    move-result-wide v0

    new-instance p0, Ljava/lang/StringBuilder;

    const-string v2, "square side="

    invoke-direct {p0, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {p0, v0, v1}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 143
    :cond_1
    instance-of v0, p0, Lfx/java/java17/Shapes$Kite;

    if-eqz v0, :cond_2

    check-cast p0, Lfx/java/java17/Shapes$Kite;

    .line 144
    iget-wide v0, p0, Lfx/java/java17/Shapes$Kite;->w:D

    iget-wide v2, p0, Lfx/java/java17/Shapes$Kite;->h:D

    new-instance p0, Ljava/lang/StringBuilder;

    const-string v4, "kite "

    invoke-direct {p0, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {p0, v0, v1}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    const-string v0, "x"

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v2, v3}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 145
    :cond_2
    instance-of v0, p0, Lfx/java/java17/Shapes$Poly;

    if-eqz v0, :cond_3

    move-object v1, p0

    check-cast v1, Lfx/java/java17/Shapes$Poly;

    invoke-virtual {v1}, Lfx/java/java17/Shapes$Poly;->sides()I

    move-result v2

    const/4 v3, 0x3

    if-ne v2, v3, :cond_3

    .line 146
    invoke-virtual {v1}, Lfx/java/java17/Shapes$Poly;->label()Ljava/lang/String;

    move-result-object p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "triangle "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    :cond_3
    if-eqz v0, :cond_4

    .line 147
    check-cast p0, Lfx/java/java17/Shapes$Poly;

    .line 148
    invoke-virtual {p0}, Lfx/java/java17/Shapes$Poly;->sides()I

    move-result p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "poly sides="

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 150
    :cond_4
    const-string p0, "none"

    return-object p0
.end method

.method public static describeKind(II)Ljava/lang/String;
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "kind",
            "size"
        }
    .end annotation

    int-to-double v0, p1

    add-int/lit8 p1, p1, 0x1

    int-to-double v2, p1

    .line 154
    invoke-static {p0, v0, v1, v2, v3}, Lfx/java/java17/Shapes;->make(IDD)Lfx/java/java17/Shapes$Shape;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Shapes;->describe(Lfx/java/java17/Shapes$Shape;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static make(IDD)Lfx/java/java17/Shapes$Shape;
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "kind",
            "a",
            "b"
        }
    .end annotation

    if-eqz p0, :cond_3

    const/4 v0, 0x1

    if-eq p0, v0, :cond_2

    const/4 v0, 0x2

    if-eq p0, v0, :cond_1

    const/4 v0, 0x3

    if-eq p0, v0, :cond_0

    .line 129
    new-instance p0, Lfx/java/java17/Shapes$Kite;

    invoke-direct {p0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Kite;-><init>(DD)V

    return-object p0

    .line 127
    :cond_0
    new-instance p0, Lfx/java/java17/Shapes$Quad;

    invoke-direct {p0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Quad;-><init>(DD)V

    return-object p0

    .line 125
    :cond_1
    new-instance p0, Lfx/java/java17/Shapes$Triangle;

    invoke-direct {p0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Triangle;-><init>(DD)V

    return-object p0

    .line 123
    :cond_2
    new-instance p0, Lfx/java/java17/Shapes$Square;

    invoke-direct {p0, p1, p2}, Lfx/java/java17/Shapes$Square;-><init>(D)V

    return-object p0

    .line 121
    :cond_3
    new-instance p0, Lfx/java/java17/Shapes$Circle;

    invoke-direct {p0, p1, p2}, Lfx/java/java17/Shapes$Circle;-><init>(D)V

    return-object p0
.end method

.method public static sides(I)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "kind"
        }
    .end annotation

    const-wide/high16 v0, 0x3ff0000000000000L    # 1.0

    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    .line 158
    invoke-static {p0, v0, v1, v2, v3}, Lfx/java/java17/Shapes;->make(IDD)Lfx/java/java17/Shapes$Shape;

    move-result-object p0

    .line 159
    instance-of v0, p0, Lfx/java/java17/Shapes$Poly;

    if-eqz v0, :cond_0

    check-cast p0, Lfx/java/java17/Shapes$Poly;

    invoke-virtual {p0}, Lfx/java/java17/Shapes$Poly;->sides()I

    move-result p0

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method
