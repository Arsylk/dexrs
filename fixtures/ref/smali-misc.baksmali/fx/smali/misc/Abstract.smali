.class public abstract Lfx/smali/misc/Abstract;
.super Ljava/lang/Object;
.source "Abstract.smali"


# static fields
.field protected static sCount:I


# instance fields
.field private final mId:I


# direct methods
.method protected constructor <init>(I)V
    .registers 2

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/smali/misc/Abstract;->mId:I

    return-void
.end method

.method protected static count()I
    .registers 1

    sget v0, Lfx/smali/misc/Abstract;->sCount:I

    return v0
.end method

.method private secret()I
    .registers 1

    sget p0, Lfx/smali/misc/Abstract;->sCount:I

    return p0
.end method


# virtual methods
.method public final id()I
    .registers 1

    iget p0, p0, Lfx/smali/misc/Abstract;->mId:I

    return p0
.end method

.method public abstract run()V
.end method
