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
    .registers 4
    .param p1, "next"    # Lfx/java/interfaces/Interfaces$IntOp;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "next"
        }
    .end annotation

    .line 104
    move-object v0, p0

    .line 105
    .local v0, "self":Lfx/java/interfaces/Interfaces$IntOp;
    new-instance v1, Lfx/java/interfaces/Interfaces$IntOp$1;

    invoke-direct {v1, p0, p1, v0}, Lfx/java/interfaces/Interfaces$IntOp$1;-><init>(Lfx/java/interfaces/Interfaces$IntOp;Lfx/java/interfaces/Interfaces$IntOp;Lfx/java/interfaces/Interfaces$IntOp;)V

    return-object v1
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
