# An abstract class with abstract, final, static, private and protected members.
.class public abstract Lfx/smali/misc/Abstract;
.super Ljava/lang/Object;
.source "Abstract.smali"

.field protected static sCount:I
.field private final mId:I

.method protected constructor <init>(I)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lfx/smali/misc/Abstract;->mId:I
    return-void
.end method

.method public abstract run()V
.end method

.method public final id()I
    .registers 1
    iget v0, p0, Lfx/smali/misc/Abstract;->mId:I
    return v0
.end method

.method private secret()I
    .registers 1
    sget v0, Lfx/smali/misc/Abstract;->sCount:I
    return v0
.end method

.method protected static count()I
    .registers 1
    sget v0, Lfx/smali/misc/Abstract;->sCount:I
    return v0
.end method
