# An unresolved reflective invocation reached from <clinit> (DEOBF 4.2): Method.invoke on a
# method looked up on const-class Target enlarges during(Refl) by Target's methods.
.class public final Lf/Refl;
.super Ljava/lang/Object;

.field static V:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 4
    sput v0, Lf/Refl;->V:I
    invoke-static {}, Lf/Refl;->run()V
    return-void
.end method

.method static run()V
    .registers 4
    const-class v0, Lf/Target;
    const-string v1, "m"
    const/4 v2, 0
    new-array v2, v2, [Ljava/lang/Class;
    invoke-virtual {v0, v1, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    const/4 v1, 0
    const/4 v3, 0
    new-array v3, v3, [Ljava/lang/Object;
    invoke-virtual {v0, v1, v3}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    return-void
.end method

.method public static use()I
    .registers 1
    sget v0, Lf/Refl;->V:I
    return v0
.end method
