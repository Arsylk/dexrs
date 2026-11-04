.class public interface abstract Lfx/java/invoke/Invoke$Shape;
.super Ljava/lang/Object;
.source "Invoke.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/invoke/Invoke;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "Shape"
.end annotation


# virtual methods
.method public abstract area()D
.end method

.method public abstract combine(IJLjava/lang/Object;DILjava/lang/String;)I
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
.end method

.method public name()Ljava/lang/String;
    .registers 1

    .line 10
    const-string p0, "shape"

    return-object p0
.end method
