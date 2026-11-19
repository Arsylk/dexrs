.class public Lan/Neg;
.super Ljava/lang/Object;
.source "Neg.java"

# The negatives of tests/anon.rs: anonymous classes the anonymous-classes pass must leave as
# local classes. main prints what each method computes.

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static id(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 1
    return-object p0
.end method

# Neg$1 is created at two sites.
.method public static twoSites(Z)Ljava/lang/String;
    .registers 3
    if-eqz p0, :other
    new-instance v0, Lan/Neg$1;
    const-string v1, "a"
    invoke-direct {v0, v1}, Lan/Neg$1;-><init>(Ljava/lang/String;)V
    goto :done
    :other
    new-instance v0, Lan/Neg$1;
    const-string v1, "b"
    invoke-direct {v0, v1}, Lan/Neg$1;-><init>(Ljava/lang/String;)V
    :done
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Neg$2 is named by a cast.
.method public static cast()I
    .registers 1
    new-instance v0, Lan/Neg$2;
    invoke-direct {v0}, Lan/Neg$2;-><init>()V
    invoke-static {v0}, Lan/Neg;->id(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Lan/Neg$2;
    invoke-virtual {v0}, Lan/Neg$2;->two()I
    move-result v0
    return v0
.end method

# Neg$3 is named by a class literal.
.method public static literal()Z
    .registers 2
    new-instance v0, Lan/Neg$3;
    invoke-direct {v0}, Lan/Neg$3;-><init>()V
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    const-class v1, Lan/Neg$3;
    if-ne v0, v1, :no
    const/4 v0, 0x1
    return v0
    :no
    const/4 v0, 0x0
    return v0
.end method

# Neg$4 stores a value that may throw before its superclass constructor runs.
.method public static early(Ljava/lang/String;)Ljava/lang/String;
    .registers 2
    new-instance v0, Lan/Neg$4;
    invoke-direct {v0, p0}, Lan/Neg$4;-><init>(Ljava/lang/String;)V
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static countdown(I)I
    .registers 4
    const/4 v0, 0x0
    move v1, p0
    :head
    new-instance v2, Lan/Neg$5;
    invoke-direct {v2, v1}, Lan/Neg$5;-><init>(I)V
    invoke-virtual {v2}, Lan/Neg$5;->ok()Z
    move-result v2
    if-eqz v2, :end
    add-int/lit8 v1, v1, -0x1
    add-int/lit8 v0, v0, 0x1
    goto :head
    :end
    return v0
.end method

# Neg$6 ignores its constructor parameter (R8 drops an unread this$0 field and keeps the
# parameter); the creation passes `this`, which goes with it: the class is inlined.
.method public ignored()Ljava/lang/String;
    .registers 2
    new-instance v0, Lan/Neg$6;
    invoke-direct {v0, p0}, Lan/Neg$6;-><init>(Lan/Neg;)V
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static noisy(Lan/Neg;)Lan/Neg;
    .registers 3
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    const-string v1, "noisy"
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    return-object p0
.end method

# Neg$7 ignores its constructor parameter too, but the argument has an effect.
.method public effect()Ljava/lang/String;
    .registers 2
    new-instance v0, Lan/Neg$7;
    invoke-static {p0}, Lan/Neg;->noisy(Lan/Neg;)Lan/Neg;
    move-result-object v1
    invoke-direct {v0, v1}, Lan/Neg$7;-><init>(Lan/Neg;)V
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Neg$8 stores a literal into a final field after its superclass call: as an initialiser the
# field would be a constant variable (JLS 4.12.4), so the store stays in the constructor.
.method public static constant()I
    .registers 2
    new-instance v0, Lan/Neg$8;
    invoke-direct {v0}, Lan/Neg$8;-><init>()V
    invoke-virtual {v0}, Lan/Neg$8;->k()I
    move-result v0
    return v0
.end method

# Neg$9 has a class nested in it, Neg$9$1, whose code reads Neg$9's instance (`this$0`): no
# Java expression in an anonymous body names that instance as `C.this`, so Neg$9 stays local.
.method public static nestedThis()I
    .registers 1
    new-instance v0, Lan/Neg$9;
    invoke-direct {v0}, Lan/Neg$9;-><init>()V
    invoke-virtual {v0}, Lan/Neg$9;->run()I
    move-result v0
    return v0
.end method

# Neg$10 extends Kb, shaped as Kotlin's renamed BaseContinuationImpl: coroutine machinery,
# decided as before R1 (the variable holding it refuses) and left for the Kotlin printer.
.method public static coroutine(Lan/Ka;)Ljava/lang/String;
    .registers 2
    new-instance v0, Lan/Neg$10;
    invoke-direct {v0, p0}, Lan/Neg$10;-><init>(Lan/Ka;)V
    invoke-virtual {v0, v0}, Lan/Neg$10;->m(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/String;
    return-object v0
.end method

# Neg$11, the same over Kc, which has no coroutine shape: inlined, its variable retyped.
.method public static plain(Lan/Ka;)Ljava/lang/String;
    .registers 2
    new-instance v0, Lan/Neg$11;
    invoke-direct {v0, p0}, Lan/Neg$11;-><init>(Lan/Ka;)V
    invoke-virtual {v0, v0}, Lan/Neg$11;->m(Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    check-cast v0, Ljava/lang/String;
    return-object v0
.end method

# Neg$12 is held in a local of its own type and called twice through it on a method it declares
# and that overrides nothing: lookup from a written supertype would not find it (L4), so the
# class stays local.
.method public static heldOwn()I
    .registers 2
    new-instance v0, Lan/Neg$12;
    invoke-direct {v0}, Lan/Neg$12;-><init>()V
    invoke-virtual {v0}, Lan/Neg$12;->two()I
    move-result v1
    invoke-virtual {v0}, Lan/Neg$12;->two()I
    move-result v0
    add-int/2addr v0, v1
    return v0
.end method

# Neg$13 captures a value of the enclosing type that is not `this` (val$other): it is a
# variable, not the enclosing instance (L3 holds only when every creation passes `T.this`).
# foreign(this) prints "same", foreign(another Neg) prints "other".
.method public foreign(Lan/Neg;)Ljava/lang/String;
    .registers 3
    new-instance v0, Lan/Neg$13;
    invoke-direct {v0, p0, p1}, Lan/Neg$13;-><init>(Lan/Neg;Lan/Neg;)V
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

# Neg$14's this$0 is written again in run() before Neg$14$1 reads this$1.this$0: the chain
# proof fails (L1, "nothing else writes it"), so the read is no `Neg.this` and chain() is 0.
.method public chain()I
    .registers 2
    new-instance v0, Lan/Neg$14;
    invoke-direct {v0, p0}, Lan/Neg$14;-><init>(Lan/Neg;)V
    invoke-virtual {v0}, Lan/Neg$14;->run()I
    move-result v0
    return v0
.end method

# Neg$15 is created with an instance of Neg that is not the enclosing one: Neg$15$1's read of
# this$1.this$0 is no `Neg.this` (L1, "every creation passes the enclosing instance"), so
# chainOther() is 0 for a creation from a Neg whose instance differs.
.method public chainOther()I
    .registers 3
    new-instance v1, Lan/Neg;
    invoke-direct {v1}, Lan/Neg;-><init>()V
    new-instance v0, Lan/Neg$15;
    invoke-direct {v0, v1}, Lan/Neg$15;-><init>(Lan/Neg;)V
    invoke-virtual {v0}, Lan/Neg$15;->run()I
    move-result v0
    return v0
.end method

.method public static main([Ljava/lang/String;)V
    .registers 5
    sget-object v0, Ljava/lang/System;->out:Ljava/io/PrintStream;
    const/4 v1, 0x1
    invoke-static {v1}, Lan/Neg;->twoSites(Z)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    const/4 v1, 0x0
    invoke-static {v1}, Lan/Neg;->twoSites(Z)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-static {}, Lan/Neg;->cast()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    invoke-static {}, Lan/Neg;->literal()Z
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Z)V
    const/4 v1, 0x3
    invoke-static {v1}, Lan/Neg;->countdown(I)I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    new-instance v2, Lan/Neg;
    invoke-direct {v2}, Lan/Neg;-><init>()V
    invoke-virtual {v2}, Lan/Neg;->ignored()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-virtual {v2}, Lan/Neg;->effect()Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-static {}, Lan/Neg;->constant()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    invoke-static {}, Lan/Neg;->nestedThis()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    const/4 v2, 0x0
    invoke-static {v2}, Lan/Neg;->coroutine(Lan/Ka;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-static {v2}, Lan/Neg;->plain(Lan/Ka;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-static {}, Lan/Neg;->heldOwn()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    new-instance v2, Lan/Neg;
    invoke-direct {v2}, Lan/Neg;-><init>()V
    new-instance v3, Lan/Neg;
    invoke-direct {v3}, Lan/Neg;-><init>()V
    invoke-virtual {v2, v2}, Lan/Neg;->foreign(Lan/Neg;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-virtual {v2, v3}, Lan/Neg;->foreign(Lan/Neg;)Ljava/lang/String;
    move-result-object v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(Ljava/lang/String;)V
    invoke-virtual {v2}, Lan/Neg;->chain()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    invoke-virtual {v2}, Lan/Neg;->chainOther()I
    move-result v1
    invoke-virtual {v0, v1}, Ljava/io/PrintStream;->println(I)V
    return-void
.end method
