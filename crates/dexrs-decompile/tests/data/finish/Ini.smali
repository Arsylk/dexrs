# Ini, IniT: the class-initialisation helper `dexrs$init` (docs/STRUCTURE.md §2 step 5).
# Ini.touch() is R8's `new-instance IniT; throw null`, the allocation kept only for IniT's
# class initialisation. Ini.load(Class) calls every member the helper's body names, as the
# applications do: finish declares the helper only in a program that interns them.
.class public Lt/Ini;
.super Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static load(Ljava/lang/Class;)V
    .registers 4
    :try_start_0
    invoke-virtual {p0}, Ljava/lang/Class;->getName()Ljava/lang/String;
    move-result-object v0
    invoke-virtual {p0}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;
    move-result-object v1
    const/4 v2, 0x1
    invoke-static {v0, v2, v1}, Ljava/lang/Class;->forName(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;
    :try_end_0
    .catch Ljava/lang/ClassNotFoundException; {:try_start_0 .. :try_end_0} :catch_0
    return-void

    :catch_0
    move-exception v0
    new-instance v1, Ljava/lang/NoClassDefFoundError;
    invoke-virtual {v0}, Ljava/lang/Throwable;->getMessage()Ljava/lang/String;
    move-result-object v0
    invoke-direct {v1, v0}, Ljava/lang/NoClassDefFoundError;-><init>(Ljava/lang/String;)V
    throw v1
.end method

.method public static touch()V
    .registers 2
    new-instance v0, Lt/IniT;
    const/4 v1, 0x0
    throw v1
.end method
