.class public final Lfx/java/java17/Shapes$Triangle;
.super Lfx/java/java17/Shapes$Poly;
.source "Shapes.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Triangle"
.end annotation


# instance fields
.field private final base:D

.field private final height:D


# direct methods
.method public constructor <init>(DD)V
    .registers 6
    .param p1, "base"    # D
    .param p3, "height"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "base",
            "height"
        }
    .end annotation

    .line 72
    const/4 v0, 0x3

    invoke-direct {p0, v0}, Lfx/java/java17/Shapes$Poly;-><init>(I)V

    .line 73
    iput-wide p1, p0, Lfx/java/java17/Shapes$Triangle;->base:D

    .line 74
    iput-wide p3, p0, Lfx/java/java17/Shapes$Triangle;->height:D

    .line 75
    return-void
.end method


# virtual methods
.method public area()D
    .registers 5

    .line 79
    iget-wide v0, p0, Lfx/java/java17/Shapes$Triangle;->base:D

    iget-wide v2, p0, Lfx/java/java17/Shapes$Triangle;->height:D

    mul-double/2addr v0, v2

    const-wide/high16 v2, 0x4000000000000000L    # 2.0

    div-double/2addr v0, v2

    return-wide v0
.end method
