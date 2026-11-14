.class public final Lri/Impl;
.super Ljava/lang/Object;
.source "Impl.java"

# interfaces
.implements Lri/Iface;


# static fields
.field static final Z:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 11
    const/16 v0, 0x3e8

    invoke-static {v0}, Lri/Use;->mark(I)I

    move-result v0

    sput v0, Lri/Impl;->Z:I

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 9
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public get()I
    .registers 2

    .line 16
    const/4 v0, 0x5

    return v0
.end method
