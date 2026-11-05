.class public final Lfx/java/java17/Shapes$Square;
.super Ljava/lang/Object;
.source "Shapes.java"

# interfaces
.implements Lfx/java/java17/Shapes$Shape;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Square"
.end annotation


# instance fields
.field private final side:D


# direct methods
.method public constructor <init>(D)V
    .registers 3
    .param p1, "side"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "side"
        }
    .end annotation

    .line 39
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 40
    iput-wide p1, p0, Lfx/java/java17/Shapes$Square;->side:D

    .line 41
    return-void
.end method


# virtual methods
.method public area()D
    .registers 5

    .line 49
    iget-wide v0, p0, Lfx/java/java17/Shapes$Square;->side:D

    iget-wide v2, p0, Lfx/java/java17/Shapes$Square;->side:D

    mul-double/2addr v0, v2

    return-wide v0
.end method

.method public side()D
    .registers 3

    .line 44
    iget-wide v0, p0, Lfx/java/java17/Shapes$Square;->side:D

    return-wide v0
.end method
