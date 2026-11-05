.class public interface abstract Lfx/java/java17/Shapes$Shape;
.super Ljava/lang/Object;
.source "Shapes.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Shapes;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Shape"
.end annotation


# virtual methods
.method public abstract area()D
.end method

.method public label()Ljava/lang/String;
    .registers 2

    .line 18
    const-string v0, "shape"

    return-object v0
.end method
