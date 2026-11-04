.class public interface abstract Lfx/java/interfaces/Interfaces$IntOp;
.super Ljava/lang/Object;
.source "Interfaces.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/interfaces/Interfaces;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x609
    name = "IntOp"
.end annotation

.annotation runtime Ljava/lang/FunctionalInterface;
.end annotation


# virtual methods
.method public andThen(Lfx/java/interfaces/Interfaces$IntOp;)Lfx/java/interfaces/Interfaces$IntOp;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "next"
        }
    .end annotation

    .line 105
    new-instance v0, Lfx/java/interfaces/Interfaces$IntOp$1;

    invoke-direct {v0, p0, p1, p0}, Lfx/java/interfaces/Interfaces$IntOp$1;-><init>(Lfx/java/interfaces/Interfaces$IntOp;Lfx/java/interfaces/Interfaces$IntOp;Lfx/java/interfaces/Interfaces$IntOp;)V

    return-object v0
.end method

.method public abstract apply(II)I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation
.end method
