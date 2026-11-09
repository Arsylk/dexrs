.class public Lr8/Bnd;
.super Ljava/lang/Object;

.field public static s:Ljava/lang/String;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

# R8 inlined `() -> s.trim()` into the lambda class: no null check before the creation.
.method public static make(Ljava/lang/String;)Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/String;",
            ")",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/BndA;
    invoke-direct {v0, p0}, Lr8/BndA;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

# javac's `s::trim`: Objects.requireNonNull(s) right before the creation.
.method public static checked(Ljava/lang/String;)Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/String;",
            ")",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
    invoke-static {p0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;
    new-instance v0, Lr8/BndB;
    invoke-direct {v0, p0}, Lr8/BndB;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

# R8's `() -> s.length()` with the result unused: getClass() is the null check left.
.method public static run(Ljava/lang/String;)Ljava/lang/Runnable;
    .registers 2
    new-instance v0, Lr8/BndC;
    invoke-direct {v0, p0}, Lr8/BndC;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

# A receiver read from a field at the creation: moving the read into a lambda would
# change when it happens.
.method public static field()Ljava/util/function/Supplier;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/function/Supplier<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/BndD;
    sget-object v1, Lr8/Bnd;->s:Ljava/lang/String;
    invoke-direct {v0, v1}, Lr8/BndD;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

# R8's `t -> s.concat(t)` over a Function: the lambda takes the interface's parameter.
.method public static concat(Ljava/lang/String;)Ljava/util/function/Function;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/String;",
            ")",
            "Ljava/util/function/Function<",
            "Ljava/lang/String;",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
    new-instance v0, Lr8/BndE;
    invoke-direct {v0, p0}, Lr8/BndE;-><init>(Ljava/lang/String;)V
    return-object v0
.end method

# R8's `() -> t.start()`: a void method, called by the lambda's expression body.
.method public static start(Ljava/lang/Thread;)Ljava/lang/Runnable;
    .registers 2
    new-instance v0, Lr8/BndF;
    invoke-direct {v0, p0}, Lr8/BndF;-><init>(Ljava/lang/Thread;)V
    return-object v0
.end method
