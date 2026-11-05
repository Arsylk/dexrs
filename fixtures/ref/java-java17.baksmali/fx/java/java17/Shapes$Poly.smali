.class public abstract Lfx/java/java17/Shapes$Poly;
.super Ljava/lang/Object;
.source "Shapes.java"

# interfaces
.implements Lfx/java/java17/Shapes$Shape;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x409
    name = "Poly"
.end annotation


# instance fields
.field protected final sides:I


# direct methods
.method protected constructor <init>(I)V
    .registers 2
    .param p1, "sides"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "sides"
        }
    .end annotation

    .line 57
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 58
    iput p1, p0, Lfx/java/java17/Shapes$Poly;->sides:I

    .line 59
    return-void
.end method


# virtual methods
.method public sides()I
    .registers 2

    .line 62
    iget v0, p0, Lfx/java/java17/Shapes$Poly;->sides:I

    return v0
.end method
