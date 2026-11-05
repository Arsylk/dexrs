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

    .line 11
    return-void
.end method

.method public static area(IDD)D
    .registers 7
    .param p0, "kind"    # I
    .param p1, "a"    # D
    .param p3, "b"    # D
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

    move-result-object v0

    invoke-interface {v0}, Lfx/java/java17/Shapes$Shape;->area()D

    move-result-wide v0

    return-wide v0
.end method

.method public static describe(Lfx/java/java17/Shapes$Shape;)Ljava/lang/String;
    .registers 8
    .param p0, "s"    # Lfx/java/java17/Shapes$Shape;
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

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Shapes$Circle;

    .line 140
    .local v0, "c":Lfx/java/java17/Shapes$Circle;
    invoke-virtual {v0}, Lfx/java/java17/Shapes$Circle;->r()D

    move-result-wide v1

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    const-string v4, "circle r="

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v1, v2}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 141
    .end local v0    # "c":Lfx/java/java17/Shapes$Circle;
    :cond_0
    instance-of v0, p0, Lfx/java/java17/Shapes$Square;

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Shapes$Square;

    .line 142
    .local v0, "sq":Lfx/java/java17/Shapes$Square;
    invoke-virtual {v0}, Lfx/java/java17/Shapes$Square;->side()D

    move-result-wide v1

    new-instance v3, Ljava/lang/StringBuilder;

    invoke-direct {v3}, Ljava/lang/StringBuilder;-><init>()V

    const-string v4, "square side="

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v1, v2}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 143
    .end local v0    # "sq":Lfx/java/java17/Shapes$Square;
    :cond_1
    instance-of v0, p0, Lfx/java/java17/Shapes$Kite;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Shapes$Kite;

    .line 144
    .local v0, "k":Lfx/java/java17/Shapes$Kite;
    iget-wide v1, v0, Lfx/java/java17/Shapes$Kite;->w:D

    iget-wide v3, v0, Lfx/java/java17/Shapes$Kite;->h:D

    new-instance v5, Ljava/lang/StringBuilder;

    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    const-string v6, "kite "

    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v5

    invoke-virtual {v5, v1, v2}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v2, "x"

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v3, v4}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 145
    .end local v0    # "k":Lfx/java/java17/Shapes$Kite;
    :cond_2
    instance-of v0, p0, Lfx/java/java17/Shapes$Poly;

    if-eqz v0, :cond_3

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Shapes$Poly;

    .local v0, "p":Lfx/java/java17/Shapes$Poly;
    invoke-virtual {v0}, Lfx/java/java17/Shapes$Poly;->sides()I

    move-result v1

    const/4 v2, 0x3

    if-ne v1, v2, :cond_3

    .line 146
    invoke-virtual {v0}, Lfx/java/java17/Shapes$Poly;->label()Ljava/lang/String;

    move-result-object v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "triangle "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 147
    .end local v0    # "p":Lfx/java/java17/Shapes$Poly;
    :cond_3
    instance-of v0, p0, Lfx/java/java17/Shapes$Poly;

    if-eqz v0, :cond_4

    move-object v0, p0

    check-cast v0, Lfx/java/java17/Shapes$Poly;

    .line 148
    .restart local v0    # "p":Lfx/java/java17/Shapes$Poly;
    invoke-virtual {v0}, Lfx/java/java17/Shapes$Poly;->sides()I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "poly sides="

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 150
    .end local v0    # "p":Lfx/java/java17/Shapes$Poly;
    :cond_4
    const-string v0, "none"

    return-object v0
.end method

.method public static describeKind(II)Ljava/lang/String;
    .registers 6
    .param p0, "kind"    # I
    .param p1, "size"    # I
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

    .line 154
    int-to-double v0, p1

    add-int/lit8 v2, p1, 0x1

    int-to-double v2, v2

    invoke-static {p0, v0, v1, v2, v3}, Lfx/java/java17/Shapes;->make(IDD)Lfx/java/java17/Shapes$Shape;

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Shapes;->describe(Lfx/java/java17/Shapes$Shape;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static make(IDD)Lfx/java/java17/Shapes$Shape;
    .registers 6
    .param p0, "kind"    # I
    .param p1, "a"    # D
    .param p3, "b"    # D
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

    .line 119
    packed-switch p0, :pswitch_data_0

    .line 129
    new-instance v0, Lfx/java/java17/Shapes$Kite;

    invoke-direct {v0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Kite;-><init>(DD)V

    return-object v0

    .line 127
    :pswitch_0
    new-instance v0, Lfx/java/java17/Shapes$Quad;

    invoke-direct {v0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Quad;-><init>(DD)V

    return-object v0

    .line 125
    :pswitch_1
    new-instance v0, Lfx/java/java17/Shapes$Triangle;

    invoke-direct {v0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Triangle;-><init>(DD)V

    return-object v0

    .line 123
    :pswitch_2
    new-instance v0, Lfx/java/java17/Shapes$Square;

    invoke-direct {v0, p1, p2}, Lfx/java/java17/Shapes$Square;-><init>(D)V

    return-object v0

    .line 121
    :pswitch_3
    new-instance v0, Lfx/java/java17/Shapes$Circle;

    invoke-direct {v0, p1, p2}, Lfx/java/java17/Shapes$Circle;-><init>(D)V

    return-object v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static sides(I)I
    .registers 5
    .param p0, "kind"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "kind"
        }
    .end annotation

    .line 158
    const-wide/high16 v0, 0x3ff0000000000000L    # 1.0

    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    invoke-static {p0, v0, v1, v2, v3}, Lfx/java/java17/Shapes;->make(IDD)Lfx/java/java17/Shapes$Shape;

    move-result-object v0

    .line 159
    .local v0, "s":Lfx/java/java17/Shapes$Shape;
    instance-of v1, v0, Lfx/java/java17/Shapes$Poly;

    if-eqz v1, :cond_0

    move-object v1, v0

    check-cast v1, Lfx/java/java17/Shapes$Poly;

    .local v1, "p":Lfx/java/java17/Shapes$Poly;
    invoke-virtual {v1}, Lfx/java/java17/Shapes$Poly;->sides()I

    move-result v2

    goto :goto_0

    .end local v1    # "p":Lfx/java/java17/Shapes$Poly;
    :cond_0
    const/4 v2, 0x0

    :goto_0
    return v2
.end method
