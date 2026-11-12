.class public interface abstract Lcom/github/megatronking/stringfog/IStringFog;
.super Ljava/lang/Object;
.source "IStringFog.java"


# virtual methods
.method public abstract decrypt([B[B)Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "value",
            "key"
        }
    .end annotation
.end method

.method public abstract encrypt(Ljava/lang/String;[B)[B
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "str",
            "key"
        }
    .end annotation
.end method

.method public abstract shouldFog(Ljava/lang/String;)Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "str"
        }
    .end annotation
.end method
