.class public Lfx/java/java17/Shapes$Quad;
.super Lfx/java/java17/Shapes$Poly;
.source "Shapes.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x9
    name = "Quad"
.end annotation


# instance fields
.field protected final h:D

.field protected final w:D


# direct methods
.method public constructor <init>(DD)V
    .registers 6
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

    .line 89
    const/4 v0, 0x4

    invoke-direct {p0, v0}, Lfx/java/java17/Shapes$Poly;-><init>(I)V

    .line 90
    iput-wide p1, p0, Lfx/java/java17/Shapes$Quad;->w:D

    .line 91
    iput-wide p3, p0, Lfx/java/java17/Shapes$Quad;->h:D

    .line 92
    return-void
.end method


# virtual methods
.method public area()D
    .registers 5

    .line 96
    iget-wide v0, p0, Lfx/java/java17/Shapes$Quad;->w:D

    iget-wide v2, p0, Lfx/java/java17/Shapes$Quad;->h:D

    mul-double/2addr v0, v2

    return-wide v0
.end method
