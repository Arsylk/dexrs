.class public Lfx/java/java17/Shapes$Kite;
.super Lfx/java/java17/Shapes$Quad;
.source "Shapes.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Kite"
.end annotation


# direct methods
.method public constructor <init>(DD)V
    .registers 5
    .param p1, "w"    # D
    .param p3, "h"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "w",
            "h"
        }
    .end annotation

    .line 103
    invoke-direct {p0, p1, p2, p3, p4}, Lfx/java/java17/Shapes$Quad;-><init>(DD)V

    .line 104
    return-void
.end method


# virtual methods
.method public area()D
    .registers 5

    .line 108
    invoke-super {p0}, Lfx/java/java17/Shapes$Quad;->area()D

    move-result-wide v0

    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    div-double/2addr v0, v2

    return-wide v0
.end method

.method public label()Ljava/lang/String;
    .registers 2

    .line 113
    const-string v0, "kite"

    return-object v0
.end method
