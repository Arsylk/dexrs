.class public interface abstract Lri/Iface;
.super Ljava/lang/Object;
.source "Iface.java"


# static fields
.field public static final Y:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    const/16 v0, 0x64

    .line 11
    invoke-static {v0}, Lri/Use;->mark(I)I

    move-result v0

    sput v0, Lri/Iface;->Y:I

    return-void
.end method


# virtual methods
.method public abstract get()I
.end method
